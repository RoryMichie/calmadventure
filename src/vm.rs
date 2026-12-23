//! The VM: runs matched code, and takes a stream, matches it against the
//! root patterns, and runs the result. It never hears of saying, typing
//! or taking; those are patterns the standard library makes from the host
//! calls below.

use crate::english;
use crate::logic::{self, Term};
use crate::matcher::*;
use crate::pattern::*;
use crate::watch::{Read, Watching};
use crate::world::*;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::rc::{Rc, Weak};

/// Why running something stopped early.
#[derive(Debug, Clone, PartialEq)]
pub enum Signal {
    /// `@stop()`, caught by `@attempt`.
    Stop,
    /// Something only the host can do. The turn that asked is over.
    Host(Request),
    Fault(String),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Request {
    Undo,
    Restart,
    Quit,
    Save,
    Restore,
}

pub type Outcome = Result<Value, Signal>;

pub fn fault<T>(message: impl Into<String>) -> Result<T, Signal> {
    Err(Signal::Fault(message.into()))
}

/// What `@name(...)` can be. `@packet(x)` is read by the matcher.
pub const HOST_CALLS: &[&str] = &[
    // Values
    "nothing", "true", "false", "number", "quote", "character", "text", "concat", "list", "stream",
    // Arithmetic and comparison
    "add", "subtract", "multiply", "divide", "remainder", "less", "equal", "not", "type",
    // Running
    "if", "while", "run", "attempt", "stop", "fail",
    // Lists
    "map", "filter", "join", "count", "item", "contains", "from", "range", "without", "shuffle", "sort", "reverse",
    // English
    "indefinite", "english-list", "capital",
    // The world
    "variable", "property", "object", "create", "become", "is-a", "instances", "kind-of", "reference", "get", "set", "has",
    "move", "location", "contents", "it", "set-it", "name", "proper", "rename", "alias", "action-called", "random",
    // Patterns and streams
    "command", "use", "compile", "execute", "retry",
    // Conditions, looked into as well as run
    "verb", "about", "call", "find", "moments", "pasts", "mark", "implies", "follow", "watch", "watch-each",
    "begin-watching",
    // The past
    "turn", "did", "recall", "freshly", "was-so", "past-of",
    // The host
    "print", "print-on", "begin-turn", "fix-dice", "undo", "restart", "quit", "save", "restore",
];

/// The host calls that would change a snapshot, so can't happen while
/// matching.
const WRITES: &[&str] = &[
    "variable", "property", "object", "create", "become", "set", "move", "set-it", "rename", "alias", "random", "shuffle", "command",
    "use", "verb", "watch", "watch-each", "begin-watching", "did", "past-of", "fix-dice", "undo", "restart", "quit", "save", "restore",
];

/// The host calls that depend on nothing but what they are given.
const SETTLED: &[&str] = &[
    "nothing", "true", "false", "number", "quote", "character", "text", "concat", "list", "add", "subtract", "multiply",
    "divide", "remainder", "less", "equal", "not", "type", "if", "run", "join", "count", "item", "contains", "from",
    "indefinite", "english-list", "capital",
];

/// Groups the VM looks in by name, which may be empty.
const KNOWN_GROUPS: &[&str] = &["phrase", "root", "declaration", "blank", "skim", "tail", "command", "pronoun", "verbatim"];

const MAX_DEPTH: usize = 4000;
const SWEEP_LEAST: usize = 256;
const MAX_RANGE: i64 = 1_000_000;

pub struct Vm {
    pub world: World,
    /// What has been printed and not yet taken by the host.
    pub out: String,
    pub errors: Vec<String>,
    pub dir: PathBuf,
    /// Whether the line just executed took a turn, and so can be undone.
    pub turned: bool,
    matching: usize,
    stream: Rc<Vec<Sym>>,
    misunderstanding: bool,
    depth: usize,
    /// What `@call` last named, until it is taken up by what knows it.
    named: BTreeMap<Name, Value>,
    /// Whether what `@recall` last found is what is being done now.
    struck: bool,
    /// Whether `@recall` need only look at what is being done now.
    only_current: bool,
    /// What has been looked at, while a watched condition is asked.
    pub(crate) reads: Option<BTreeSet<Read>>,
    pub(crate) watching: Option<Watching>,
    /// Conditions as `logic` sees them, by where the packet is. Keeping
    /// the packet keeps its place from being used again.
    pub(crate) unfolded: HashMap<usize, (Rc<Code>, Rc<Term>)>,
    /// The next cell's number. It never goes back, even by undo.
    next_cell: u64,
    /// Cells whose block has ended, but which something could still ask
    /// for, with the frames that are in the way.
    escaped: Vec<(Weak<Frame>, u64)>,
    /// How many of those there can be before they are looked over.
    sweep_at: usize,
}

impl Default for Vm {
    fn default() -> Vm {
        Vm::new(World::default())
    }
}

impl Vm {
    pub fn new(world: World) -> Vm {
        Vm {
            world,
            out: String::new(),
            errors: Vec::new(),
            dir: PathBuf::new(),
            turned: false,
            matching: 0,
            stream: Rc::new(Vec::new()),
            misunderstanding: false,
            depth: 0,
            named: BTreeMap::new(),
            struck: false,
            only_current: false,
            reads: None,
            watching: None,
            unfolded: HashMap::new(),
            next_cell: 0,
            escaped: Vec::new(),
            sweep_at: SWEEP_LEAST,
        }
    }

    /// Go to another state of the same story, giving the one left.
    pub fn replace_world(&mut self, world: World) -> World {
        self.watching = None;
        // Those were cells of the other world
        self.escaped.clear();
        std::mem::replace(&mut self.world, world)
    }

    pub fn take_output(&mut self) -> String {
        std::mem::take(&mut self.out)
    }

    pub fn known_group(&self, group: &str) -> bool {
        KNOWN_GROUPS.contains(&group)
    }

    /// Whether these words start with all the words some phrase begins
    /// with, so that they can't be a new name.
    pub fn begins_phrase(&self, words: &str) -> bool {
        let Some(defs) = self.world.groups.get("phrase") else { return false };
        defs.iter().any(|i| {
            // Nearly all of them differ at once
            let Some(Elem::Literal(first)) = self.world.defs[*i].elems.first() else { return false };
            let mut typed = words.chars();
            if !first.iter().all(|c| typed.next().is_some_and(|t| t as Sym == *c)) {
                return false;
            }
            let mut lead = String::new();
            for elem in &self.world.defs[*i].elems {
                match elem {
                    Elem::Literal(text) => lead.extend(text.iter().filter_map(|c| char_of(*c))),
                    Elem::Space => lead.push(' '),
                    _ => break,
                }
            }
            let lead = lead.trim();
            if lead.is_empty() {
                return false;
            }
            // `item` and `total score` can be names, although `item 3 of
            // things` and `total score of players` can't
            let elems = &self.world.defs[*i].elems;
            let whole = elems.iter().all(|e| matches!(e, Elem::Literal(_) | Elem::Space));
            let mut later = elems.iter().skip_while(|e| matches!(e, Elem::Literal(_) | Elem::Space)).filter_map(|e| match e {
                Elem::Literal(text) => Some(text.iter().filter_map(|c| char_of(*c)).collect::<String>()),
                _ => None,
            });
            words.strip_prefix(lead).is_some_and(|rest| {
                if whole && rest.is_empty() {
                    return true;
                }
                let mut rest = rest;
                rest.starts_with(' ')
                    && later.all(|text| {
                        let found = rest.find(text.trim()).map(|at| &rest[at + text.trim().len()..]);
                        rest = found.unwrap_or("");
                        found.is_some()
                    })
            })
        })
    }

    // What `let` makes

    /// Run a block. Each name made in it is in a frame of its own, for the
    /// statements after.
    fn block(&mut self, nodes: &[Rc<Node>], env: &Env) -> Outcome {
        if !nodes.iter().any(|n| matches!(**n, Node::Let(..))) {
            let mut last = Value::Nothing;
            for node in nodes {
                last = self.eval(node, env)?;
            }
            return Ok(last);
        }
        let mut inner = env.clone();
        let mut made = 0;
        let mut result = Ok(Value::Nothing);
        for node in nodes {
            result = match &**node {
                Node::Let(name, value) => self.eval(value, &inner).map(|value| {
                    let after_last = self.world.cells.last_key_value().map_or(0, |(id, _)| id + 1);
                    let id = self.next_cell.max(after_last);
                    self.next_cell = id + 1;
                    Rc::make_mut(&mut self.world.cells).insert(id, value);
                    inner = Some(Rc::new(Frame { vars: vec![(name.clone(), Value::Cell(id))], parent: inner.take() }));
                    made += 1;
                    Value::Nothing
                }),
                _ => self.eval(node, &inner),
            };
            if result.is_err() {
                break;
            }
        }
        // A frame that something else has, such as a quote given back, may
        // be asked for its name later
        let mut held = false;
        while made > 0 {
            made -= 1;
            let Some(frame) = inner.take() else { break };
            let Some((_, Value::Cell(id))) = frame.vars.first() else { break };
            let id = *id;
            inner = frame.parent.clone();
            held |= Rc::strong_count(&frame) > 1;
            if held {
                self.escaped.push((Rc::downgrade(&frame), id));
            } else {
                Rc::make_mut(&mut self.world.cells).remove(&id);
            }
        }
        if self.escaped.len() >= self.sweep_at {
            self.sweep();
        }
        result
    }

    /// Let go of the cells nothing can ask for any more.
    fn sweep(&mut self) {
        let (kept, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut self.escaped).into_iter().partition(|(frame, _)| frame.strong_count() > 0);
        self.escaped = kept;
        self.sweep_at = SWEEP_LEAST.max(self.escaped.len() * 2);
        if !gone.is_empty() {
            let cells = Rc::make_mut(&mut self.world.cells);
            for (_, id) in gone {
                cells.remove(&id);
            }
        }
    }

    // The loop everything comes down to

    /// What the player typed. Only characters can get in this way.
    pub fn turn(&mut self, line: &str) -> Outcome {
        let mut stream = vec![self.world.meta("command-start")];
        stream.extend(chars(line.trim()));
        stream.push(self.world.meta("command-end"));
        self.execute(stream)
    }

    /// Begin play from a compiled story.
    pub fn start(&mut self, seed: u64) -> Outcome {
        self.world.random = seed;
        let stream = vec![self.world.meta("play-start")];
        self.execute(stream)
    }

    /// What the root pattern `#status` says, for a line that is always
    /// in view. Nothing, if there isn't one or it goes wrong.
    pub fn status(&mut self) -> String {
        let asked = self.world.meta("status");
        let root = self.world.groups.get("root").cloned().unwrap_or_default();
        if !root.iter().any(|i| self.world.defs[*i].elems.first() == Some(&Elem::Meta(asked))) {
            return String::new();
        }
        let outer = std::mem::take(&mut self.out);
        self.matching += 1;
        let result = self.execute(vec![asked]);
        self.matching -= 1;
        let said = std::mem::replace(&mut self.out, outer);
        if result.is_ok() { said } else { String::new() }
    }

    /// Match a whole stream against the root patterns and run it.
    pub fn execute(&mut self, stream: impl Into<Rc<Vec<Sym>>>) -> Outcome {
        let stream = stream.into();
        let mut matcher = Matcher::new(stream.clone(), Vec::new());
        matcher.runs_now = true;
        let found = matcher.group(self, 0, &"root".into(), 0);
        if let Some(signal) = matcher.fault.take() {
            return Err(signal);
        }
        let whole: Vec<Reading> = found.iter().filter(|r| r.end == stream.len()).cloned().collect();
        let node = match best(0, &whole) {
            None => return self.misunderstand(&stream, matcher.far, None),
            Some(reading) => reading.node,
        };
        if let Some(choice) = find_choice(&node) {
            return self.misunderstand(&stream, matcher.far, Some(choice));
        }
        let outer = std::mem::replace(&mut self.stream, stream);
        let result = self.eval(&node, &None);
        self.stream = outer;
        result
    }

    /// Hand a report of a stream that couldn't be read to the pattern
    /// `#misunderstood (report: symbol)`. The report is a list: the
    /// reason, the scope, the words it stopped at, the choices, where they
    /// were in the stream, the stream, and the whole line as text.
    fn misunderstand(&mut self, stream: &Rc<Vec<Sym>>, far: Far, choice: Option<&Node>) -> Outcome {
        let first = stream.iter().position(|c| *c >= 0 && !is_blank(*c)).unwrap_or(stream.len());
        let line = show(&self.world, &stream.iter().copied().filter(|c| *c >= 0 || matches!(self.world.meta_of(*c), Some(Meta::Value(_)))).collect::<Vec<_>>());
        if self.misunderstanding {
            return fault(format!("nothing knows what to do about a line that can't be read: {}", show(&self.world, stream)));
        }
        let mut choices = Vec::new();
        let (mut from, mut to) = (far.at, far.at);
        let reason = if let Some(Node::Choice { start, end, options }) = choice {
            (from, to) = (*start, *end);
            choices = options.iter().filter_map(|o| if let Node::Object(id) = **o { Some(Value::Object(id)) } else { None }).collect();
            if choices.len() == options.len() { "which" } else { "ambiguous" }
        } else if first == stream.len() {
            "empty"
        } else if far.at <= first {
            "verb"
        } else if stream.get(far.at).is_none_or(|c| *c < 0 && !matches!(self.world.meta_of(*c), Some(Meta::Value(_)))) {
            "missing"
        } else if far.scope.is_some() {
            "scope"
        } else {
            "sentence"
        };
        let rest: Vec<Sym> = stream[from.min(stream.len())..].iter().copied().filter(|c| *c >= 0).collect();
        let text = |t: &str| Value::Text(t.into());
        let report = Value::List(Rc::new(vec![
            text(reason),
            text(far.scope.as_deref().unwrap_or("")),
            text(&show(&self.world, &rest)),
            Value::List(Rc::new(choices)),
            Value::Number(from as i64),
            Value::Number(to as i64),
            Value::Stream(stream.clone()),
            text(line.trim()),
        ]));
        let start = self.world.meta("misunderstood");
        let before = self.world.metas.len();
        let stream = Rc::new(vec![start, self.world.symbol(report)]);
        self.misunderstanding = true;
        let result = self.execute(stream.clone());
        self.misunderstanding = false;
        // The report's symbol was only for this, so unless the story kept
        // the stream, don't keep one for every mistyped line
        if Rc::strong_count(&stream) == 1 && self.world.metas.len() == before + 1 {
            Rc::make_mut(&mut self.world.metas).pop();
        }
        result
    }

    // Running

    pub fn run(&mut self, value: Value) -> Outcome {
        match value {
            Value::Code(code) => self.eval(&code.node, &code.env),
            Value::Cell(id) => self.get(Place::Cell(id)),
            value => Ok(value),
        }
    }

    fn run_with(&mut self, value: &Value, name: &Name, given: Value) -> Outcome {
        match value {
            Value::Code(code) => {
                let frame = Frame { vars: vec![(name.clone(), given)], parent: code.env.clone() };
                self.eval(&code.node, &Some(Rc::new(frame)))
            }
            value => Ok(value.clone()),
        }
    }

    /// Run something for its value while matching, when nothing may
    /// change.
    pub fn look(&mut self, node: &Node) -> Outcome {
        self.matching += 1;
        let result = self.eval(node, &None);
        self.matching -= 1;
        result
    }

    /// What the condition just asked called things, for when its body can't
    /// run until others have been asked.
    pub(crate) fn take_named(&mut self) -> BTreeMap<Name, Value> {
        std::mem::take(&mut self.named)
    }

    pub(crate) fn put_named(&mut self, named: BTreeMap<Name, Value>) {
        self.named = named;
    }

    /// The same for a packet.
    pub fn look_at(&mut self, value: Value) -> Outcome {
        self.matching += 1;
        let result = self.run(value);
        self.matching -= 1;
        result
    }

    /// Ask a condition about a thing.
    pub(crate) fn matching_with(&mut self, object: u32, test: Value) -> Result<bool, Signal> {
        self.matching += 1;
        let result = self.run_about(Value::Object(object), test);
        self.matching -= 1;
        Ok(self.truth(&result?))
    }

    /// Run those of some rules whose conditions are true, and give whether
    /// one took the place of the rest. A rule is a list of its condition,
    /// its body, and whether it does that; the newest is first. They are
    /// put in order from the closest, or the newest where neither of two is
    /// closer, and one that says `instead` replaces all that come after it
    /// there. All of that is settled before any runs. They can then be run
    /// from the other end.
    fn follow(&mut self, rules: &[Value], general_first: bool) -> Result<bool, Signal> {
        struct Live {
            test: Rc<Code>,
            body: Value,
            instead: bool,
            named: BTreeMap<Name, Value>,
        }
        let mut live: Vec<Live> = Vec::new();
        for rule in rules {
            let Value::List(parts) = rule else { return fault("a rule has to be a list") };
            let [Value::Code(test), body, instead] = &parts[..] else {
                return fault("a rule has to be a list of a condition, a body, and whether it is instead of others");
            };
            self.named.clear();
            let result = self.eval(&test.node, &test.env)?;
            if self.truth(&result) {
                live.push(Live { test: test.clone(), body: body.clone(), instead: self.truth(instead), named: self.take_named() });
            }
        }
        let mut chosen: Vec<Live> = Vec::new();
        let mut replaced = false;
        while !live.is_empty() && !replaced {
            let closest = (0..live.len()).find(|i| !(0..live.len()).any(|j| j != *i && self.closer(&live[j].test, &live[*i].test)));
            let rule = live.remove(closest.unwrap_or(0));
            replaced = rule.instead;
            chosen.push(rule);
        }
        if general_first {
            chosen.reverse();
        }
        for rule in chosen {
            self.put_named(rule.named);
            self.run(rule.body)?;
        }
        Ok(replaced)
    }

    /// Whether anything done since a turn passes a test, the latest first.
    /// The test is run with the variables at `places` as they were then.
    fn recall(&mut self, tried: bool, since: i64, places: &[Value], test: &Value) -> Result<bool, Signal> {
        self.looked_at(Read::Past);
        let mut slots = Vec::new();
        for place in places {
            let Value::Place(Place::Variable(id)) = place else { return fault("@recall needs a list of variables") };
            slots.push(*id as usize);
        }
        let now: Vec<Value> = slots.iter().map(|s| self.world.variables[*s].clone()).collect();
        let deeds = self.world.deeds.clone();
        // What is being done comes first, for a rule about its being done
        let current = deeds.iter().rfind(|d| d.what == now);
        let only_current = std::mem::replace(&mut self.only_current, false);
        let others = if only_current { &[] } else { &deeds[..] };
        for deed in current.into_iter().chain(others.iter().rev()) {
            let turn = if tried { Some(deed.tried) } else { deed.done };
            if turn.is_none_or(|t| t < since) || deed.what.len() != slots.len() {
                continue;
            }
            for (slot, value) in slots.iter().zip(&deed.what) {
                self.world.variables[*slot] = value.clone();
            }
            let result = self.run(test.clone());
            for (slot, value) in slots.iter().zip(&now) {
                self.world.variables[*slot] = value.clone();
            }
            if self.truth(&result?) {
                self.struck |= deed.what == now;
                self.only_current = only_current;
                return Ok(true);
            }
        }
        self.only_current = only_current;
        Ok(false)
    }

    /// Run a packet with something else as `it`.
    fn run_about(&mut self, it: Value, packet: Value) -> Outcome {
        let outer = self.world.it.replace(it);
        let result = self.run(packet);
        self.world.it = outer;
        result
    }

    pub fn scope_things(&mut self, scope: &str) -> Result<Vec<u32>, Signal> {
        let def = self.world.scopes[scope];
        self.matching += 1;
        let result = self.call(def, Vec::new());
        self.matching -= 1;
        let Value::List(items) = result? else { return fault(format!("the scope \"{scope}\" isn't a list")) };
        let mut things = Vec::new();
        for item in items.iter() {
            if let Value::Object(id) = item {
                if !things.contains(id) {
                    things.push(*id);
                }
            }
        }
        Ok(things)
    }

    pub fn eval(&mut self, node: &Node, env: &Env) -> Outcome {
        match node {
            Node::Literal(value) => Ok(value.clone()),
            Node::Object(id) => Ok(Value::Object(*id)),
            Node::Variable(id) => self.get(Place::Variable(*id)),
            Node::Named(names, inner) => {
                let vars = names.iter().filter_map(|n| self.named.get(n).map(|v| (n.clone(), v.clone()))).collect();
                self.eval(inner, &Some(Rc::new(Frame { vars, parent: env.clone() })))
            }
            Node::Deferred(names, inner) => Ok(match self.eval(inner, env)? {
                Value::Code(code) => {
                    let node = Rc::new(Node::Named(names.clone(), code.node.clone()));
                    Value::Code(Rc::new(Code { node, env: code.env.clone() }))
                }
                value => value,
            }),
            Node::Local(name) => {
                let value = self.local(name, env)?;
                self.run(value)
            }
            Node::Packet(name) => self.packet(name, env),
            Node::Place(name) => match self.local(name, env)? {
                Value::Cell(id) => Ok(Value::Place(Place::Cell(id))),
                _ => fault(format!("\"{name}\" is what a hole holds here, so it can't be changed")),
            },
            Node::Block(nodes) => self.block(nodes, env),
            Node::Let(_, inner) => self.eval(inner, env),
            Node::List(nodes) => {
                let mut values = Vec::with_capacity(nodes.len());
                for node in nodes {
                    values.push(self.eval(node, env)?);
                }
                Ok(Value::List(Rc::new(values)))
            }
            Node::Call { def, args } => {
                let mut vars = Vec::with_capacity(args.len());
                for (name, arg) in args {
                    let value = match arg {
                        Arg::Run(node) => self.eval(node, env)?,
                        // A hole passed straight on is the same packet
                        Arg::Unrun(node) => match &**node {
                            Node::Local(name) => self.packet(name, env)?,
                            _ => Value::Code(Rc::new(Code { node: node.clone(), env: env.clone() })),
                        },
                    };
                    vars.push((name.clone(), value));
                }
                self.call(*def, vars)
            }
            Node::Host { name, args } => {
                let mut values = Vec::with_capacity(args.len());
                for arg in args {
                    values.push(self.eval(arg, env)?);
                }
                // What `let` made is no part of the world to anyone else
                let own = name == "set" && matches!(values.first(), Some(Value::Place(Place::Cell(_))));
                if self.matching > 0 && !own && WRITES.contains(&name.as_str()) {
                    return fault(format!("@{name} would change the world, which can't be done while working out what a line means"));
                }
                self.host(name, values)
            }
            Node::Choice { .. } => fault("this could mean more than one thing"),
        }
    }

    fn local(&self, name: &str, env: &Env) -> Outcome {
        look_up(env, name).ok_or_else(|| Signal::Fault(format!("\"{name}\" has nothing in it here")))
    }

    /// What is in a hole, as it is. What `let` made is only ever handed on
    /// as something that asks for it, which keeps it from going.
    fn packet(&self, name: &Name, env: &Env) -> Outcome {
        Ok(match self.local(name, env)? {
            Value::Cell(_) => Value::Code(Rc::new(Code { node: Rc::new(Node::Local(name.clone())), env: env.clone() })),
            value => value,
        })
    }

    fn call(&mut self, index: usize, vars: Vec<(Name, Value)>) -> Outcome {
        let def = self.world.defs[index].clone();
        if self.depth >= MAX_DEPTH {
            return fault("this went too deep; something is probably calling itself for ever");
        }
        self.depth += 1;
        let result = match &def.body {
            Body::Packet(Value::Code(code)) => {
                let frame = Frame { vars, parent: code.env.clone() };
                self.eval(&code.node, &Some(Rc::new(frame)))
            }
            Body::Packet(value) => Ok(value.clone()),
            Body::Source { group, .. } => match self.compiled(index) {
                Err(message) => fault(message),
                Ok(node) => {
                    let result = self.eval(&node, &Some(Rc::new(Frame { vars, parent: None })));
                    match result {
                        Ok(value) if &**group == "tail" => self.run(value),
                        result => result,
                    }
                }
            },
        };
        self.depth -= 1;
        result.map_err(|signal| match signal {
            Signal::Fault(message) if message.lines().count() < 8 => {
                Signal::Fault(format!("{message}\n  in {} ({}:{})", def.head, def.file, def.line))
            }
            signal => signal,
        })
    }

    /// Whether what a pattern's holes hold passes its guard.
    pub fn passes(&mut self, guard: usize, args: &[(Name, Arg)]) -> Result<bool, Signal> {
        self.matching += 1;
        let mut vars = Vec::with_capacity(args.len());
        let mut result = Ok(Value::Nothing);
        for (name, arg) in args {
            let value = match arg {
                Arg::Run(node) => self.eval(node, &None),
                Arg::Unrun(node) => Ok(Value::Code(Rc::new(Code { node: node.clone(), env: None }))),
            };
            match value {
                Ok(value) => vars.push((name.clone(), value)),
                Err(signal) => {
                    result = Err(signal);
                    break;
                }
            }
        }
        if result.is_ok() {
            result = self.call(guard, vars);
        }
        self.matching -= 1;
        result.map(|value| self.truth(&value))
    }

    /// Whether code gives the same thing whenever it runs, so that its
    /// value can be known while source is being read. In a body, the holes
    /// have been seen to separately.
    pub fn settled(&mut self, node: &Node, in_body: bool, depth: usize) -> bool {
        match node {
            Node::Literal(_) | Node::Object(_) => true,
            Node::Local(_) | Node::Packet(_) => in_body,
            Node::Variable(_) | Node::Let(..) | Node::Place(_) | Node::Named(..) | Node::Deferred(..) | Node::Choice { .. } => false,
            Node::Block(nodes) | Node::List(nodes) => nodes.iter().all(|n| self.settled(n, in_body, depth)),
            Node::Host { name, args } => SETTLED.contains(&name.as_str()) && args.iter().all(|n| self.settled(n, in_body, depth)),
            Node::Call { def, args } => {
                depth < 20
                    && args.iter().all(|(_, arg)| match arg {
                        Arg::Run(node) | Arg::Unrun(node) => self.settled(node, in_body, depth),
                    })
                    && self.settled_def(*def, depth + 1)
            }
        }
    }

    pub fn settled_def(&mut self, def: usize, depth: usize) -> bool {
        self.compiled(def).is_ok_and(|body| self.settled(&body, true, depth))
    }

    /// A pattern's body as matched code, matching it if it hasn't been.
    pub fn compiled(&mut self, index: usize) -> Result<Rc<Node>, String> {
        let def = self.world.defs[index].clone();
        if let Some(node) = &*def.compiled.borrow() {
            return Ok(node.clone());
        }
        let Body::Source { text, line, group } = &def.body else { return Err("a packet needs no matching".into()) };
        let locals = def.elems.iter().filter_map(|e| if let Elem::Hole { name, .. } = e { Some(name.clone()) } else { None }).collect();
        let mut matcher = Matcher::new(text.clone(), locals);
        let start = matcher.skip_lines(self, 0);
        let node = self.whole(&mut matcher, start, group, 1, &def.file, *line)?;
        *def.compiled.borrow_mut() = Some(node.clone());
        Ok(node)
    }

    /// The one reading of a statement in source, or what is wrong with it.
    pub fn whole(&mut self, matcher: &mut Matcher, start: usize, group: &Name, locals: usize, file: &str, line: usize) -> Result<Rc<Node>, String> {
        let found = matcher.group(self, start, group, locals);
        let line_at = |m: &Matcher, pos: usize| line + m.input[..pos.min(m.input.len())].iter().filter(|c| **c == '\n' as Sym).count();
        if let Some(signal) = matcher.fault.take() {
            let what = if let Signal::Fault(message) = signal { message } else { "stopped".into() };
            return Err(format!("{file}:{}: {what}", line_at(matcher, start)));
        }
        let mut whole = Vec::new();
        let mut reached = 0;
        for reading in found.iter() {
            if matcher.ends_line(self, reading.end) {
                whole.push(reading.clone());
            }
            reached = reached.max(reading.end);
        }
        let Some(reading) = best(start, &whole) else {
            let far = &matcher.far;
            let at = if far.at > reached { far.at } else { reached };
            let at = matcher.skip_blank(self, at);
            let mut wanted = if matcher.far.at >= at { matcher.far.wanted.clone() } else { vec!["the end of the line".into()] };
            wanted.truncate(8);
            let rest = |m: &Matcher, from: usize| {
                let end = (from..m.input.len()).find(|p| m.input[*p] == '\n' as Sym).unwrap_or(m.input.len());
                show(&self.world, &m.input[from.min(end)..end])
            };
            let stuck = rest(matcher, at);
            let stuck = if stuck.is_empty() { "at the end".to_string() } else { format!("from \"{stuck}\"") };
            if let Some(Meta::Named(name)) = matcher.input.get(at).and_then(|sym| self.world.meta_of(*sym)) {
                return Err(format!(
                    "{file}:{}: I can't read this {stuck}. #{name} is a metacharacter, which can't go here. For an ordinary #, write \\#.\n  {}",
                    line_at(matcher, at),
                    rest(matcher, start)
                ));
            }
            return Err(format!("{file}:{}: I can't read this {stuck}. Expected {}.\n  {}", line_at(matcher, at), wanted.join(", or "), rest(matcher, start)));
        };
        if let Some(Node::Choice { start, end, options }) = find_choice(&reading.node) {
            let readings: Vec<String> = options.iter().map(|o| self.describe(o)).collect();
            return Err(format!(
                "{file}:{}: \"{}\" could mean more than one thing: {}.",
                line_at(matcher, *start),
                show(&self.world, &matcher.input[*start..*end]),
                readings.join("; or ")
            ));
        }
        self.remember(&reading.node).map_err(|message| format!("{file}:{}: {message}", line_at(matcher, start)))
    }

    fn describe(&self, node: &Node) -> String {
        match node {
            Node::Call { def, .. } => {
                let def = &self.world.defs[*def];
                format!("{} ({}:{})", def.head, def.file, def.line)
            }
            Node::Object(id) => self.world.objects[*id as usize].name.clone(),
            other => format!("{other:?}").chars().take(60).collect(),
        }
    }

    // Values

    pub fn truth(&self, value: &Value) -> bool {
        match value {
            Value::Nothing | Value::Bool(false) | Value::Number(0) => false,
            Value::Text(text) => !text.is_empty(),
            Value::List(items) => !items.is_empty(),
            _ => true,
        }
    }

    pub fn render(&mut self, value: &Value) -> Result<String, Signal> {
        let mut out = String::new();
        self.render_into(value, &mut out, false)?;
        Ok(out)
    }

    /// Unravel a value into text. When saying, whatever fills a hole at the
    /// start of a sentence gets a capital.
    fn render_into(&mut self, value: &Value, out: &mut String, saying: bool) -> Result<(), Signal> {
        match value {
            Value::Nothing => {}
            Value::Bool(truth) => out.push_str(if *truth { "true" } else { "false" }),
            Value::Number(number) => out.push_str(&number.to_string()),
            Value::Text(text) => out.push_str(text),
            Value::Object(id) => {
                self.looked_at(Read::Name(*id));
                out.push_str(&self.world.objects[*id as usize].name);
            }
            Value::Property(id) => out.push_str(self.world.properties.get(*id as usize).map_or("exit", |p| p)),
            Value::Variable(id) => {
                self.looked_at(Read::Variable(*id));
                let value = self.world.variables[*id as usize].clone();
                self.render_into(&value, out, saying)?;
            }
            Value::Code(_) | Value::Cell(_) => {
                let value = self.run(value.clone())?;
                self.render_into(&value, out, saying)?;
            }
            Value::List(items) => {
                let mut texts = Vec::new();
                for item in items.iter() {
                    texts.push(self.render(item)?);
                }
                out.push_str(&english::list(&texts, "and"));
            }
            Value::Stream(stream) => out.push_str(&show(&self.world, stream)),
            Value::Place(place) => {
                let value = self.get(*place)?;
                self.render_into(&value, out, saying)?;
            }
            Value::Quote { parts, it } => {
                let outer = self.world.it.clone();
                if let Some(it) = it {
                    self.world.it = Some(Value::Object(*it));
                }
                for part in parts.iter() {
                    if let Value::Text(text) = part {
                        out.push_str(text);
                        continue;
                    }
                    let from = out.len();
                    let result = self.render_into(part, out, saying);
                    if result.is_err() {
                        self.world.it = outer;
                        return result;
                    }
                    let before = out[..from].trim_end_matches(['"', '\'']);
                    let trimmed = before.trim_end();
                    let starts = trimmed.is_empty() || (trimmed.len() < before.len() && trimmed.ends_with(['.', '!', '?'])) || before.ends_with('\n');
                    if saying && starts {
                        let capital = english::capital(&out[from..]);
                        out.truncate(from);
                        out.push_str(&capital);
                    }
                }
                self.world.it = outer;
            }
        }
        Ok(())
    }

    fn equal(&mut self, a: &Value, b: &Value) -> Result<bool, Signal> {
        let is_text = |v: &Value| matches!(v, Value::Text(_) | Value::Quote { .. });
        if is_text(a) && is_text(b) {
            return Ok(self.render(a)? == self.render(b)?);
        }
        Ok(a == b)
    }

    /// Read a place. A packet kept in a property runs with `it` as the
    /// object it was read from.
    pub fn get(&mut self, place: Place) -> Outcome {
        match place {
            Place::Variable(id) => self.looked_at(Read::Variable(id)),
            Place::Property(object, property) => self.looked_up(object, Some(property)),
            Place::Cell(_) => {}
        }
        match place {
            Place::Cell(id) => match self.world.cells.get(&id).cloned() {
                Some(value) => self.run(value),
                None => fault("this was made by let in a block that has ended"),
            },
            Place::Variable(id) => {
                let value = self.world.variables[id as usize].clone();
                self.run(value)
            }
            Place::Property(object, property) => match self.world.property(object, property) {
                Some(code @ Value::Code(_)) => {
                    let outer = self.world.it.replace(Value::Object(object));
                    let result = self.run(code);
                    self.world.it = outer;
                    // It is said later, but is still about this
                    match result {
                        Ok(Value::Quote { parts, it: None }) => Ok(Value::Quote { parts, it: Some(object) }),
                        result => result,
                    }
                }
                Some(Value::Quote { parts, it: None }) => Ok(Value::Quote { parts, it: Some(object) }),
                Some(value) => Ok(value),
                None => Ok(Value::Nothing),
            },
        }
    }

    /// A number from one to another, by splitmix64.
    fn random(&mut self, low: i64, high: i64) -> i64 {
        self.world.random = self.world.random.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.world.random;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        let span = (high as i128 - low as i128 + 1) as u128;
        (low as i128 + ((z as u128 * span) >> 64) as i128) as i64
    }

    // Host calls

    fn host(&mut self, name: &str, args: Vec<Value>) -> Outcome {
        let mut args = Args { name, values: args.into_iter() };
        let truth = |t: bool| Ok(Value::Bool(t));
        let list = |items: Vec<Value>| Ok(Value::List(Rc::new(items)));
        match name {
            "nothing" => Ok(Value::Nothing),
            "true" => truth(true),
            "false" => truth(false),
            "number" => {
                let text = args.next()?;
                let text = self.render(&text)?;
                text.trim().parse().map(Value::Number).or_else(|_| fault(format!("\"{text}\" is not a number I can hold")))
            }
            "quote" => Ok(Value::Quote { parts: args.list()?, it: None }),
            "character" => {
                let code = args.number()?;
                let c = u32::try_from(code).ok().and_then(char::from_u32);
                c.map(|c| Value::Text(c.to_string().into())).ok_or_else(|| Signal::Fault(format!("{code} is not a character")))
            }
            "text" => Ok(Value::Text(args.text(self)?.into())),
            "concat" => {
                let mut out = String::new();
                while let Some(value) = args.values.next() {
                    out.push_str(&self.render(&value)?);
                }
                Ok(Value::Text(out.into()))
            }
            "list" => list(args.values.collect()),
            "stream" => Ok(Value::Stream(self.stream.clone())),

            "add" | "subtract" | "multiply" | "divide" | "remainder" => {
                let (a, b) = (args.number()?, args.number()?);
                let result = match name {
                    "add" => a.checked_add(b),
                    "subtract" => a.checked_sub(b),
                    "multiply" => a.checked_mul(b),
                    _ if b == 0 => return fault("you can't divide by zero"),
                    "divide" => a.checked_div(b),
                    _ => a.checked_rem(b),
                };
                result.map(Value::Number).ok_or_else(|| Signal::Fault("that number is too big".into()))
            }
            "less" => truth(args.number()? < args.number()?),
            "equal" => {
                let (a, b) = (args.next()?, args.next()?);
                truth(self.equal(&a, &b)?)
            }
            "not" => {
                let value = args.next()?;
                truth(!self.truth(&value))
            }
            "type" => Ok(Value::Text(args.next()?.type_name().into())),

            "if" => {
                let test = args.next()?;
                let yes = args.next()?;
                let no = args.values.next().unwrap_or(Value::Nothing);
                let chosen = if self.truth(&test) { yes } else { no };
                self.run(chosen)
            }
            "while" => {
                let (test, body) = (args.next()?, args.next()?);
                loop {
                    let value = self.run(test.clone())?;
                    if !self.truth(&value) {
                        return Ok(Value::Nothing);
                    }
                    self.run(body.clone())?;
                }
            }
            "run" => {
                let value = args.next()?;
                self.run(value)
            }
            "attempt" => {
                let body = args.next()?;
                match self.run(body) {
                    Ok(_) => truth(true),
                    Err(Signal::Stop) => truth(false),
                    Err(signal) => Err(signal),
                }
            }
            "stop" => Err(Signal::Stop),
            "fail" => fault(args.text(self)?),

            "map" | "filter" => {
                let items = args.list()?;
                // With no name for the item, it is `it`
                let hole: Option<Name> = if args.values.len() > 1 { Some(plain_name(&args.text(self)?).into()) } else { None };
                let body = args.next()?;
                let mut out = Vec::new();
                for item in items.iter() {
                    let result = if let Some(hole) = &hole {
                        self.run_with(&body, hole, item.clone())?
                    } else {
                        self.run_about(item.clone(), body.clone())?
                    };
                    if name == "map" {
                        out.push(result);
                    } else if self.truth(&result) {
                        out.push(item.clone());
                    }
                }
                list(out)
            }
            "join" => {
                let mut out = Vec::new();
                while args.values.len() > 0 {
                    out.extend(args.list()?.iter().cloned());
                }
                list(out)
            }
            "count" => Ok(Value::Number(args.list()?.len() as i64)),
            "range" => {
                let (low, high) = (args.number()?, args.number()?);
                if high.saturating_sub(low) >= MAX_RANGE {
                    return fault(format!("{low} to {high} is too many numbers for a list"));
                }
                list((low..=high).map(Value::Number).collect())
            }
            // A list without the first of its items that is something
            "without" => {
                let (items, unwanted) = (args.list()?, args.next()?);
                let mut left = items.to_vec();
                for (index, item) in items.iter().enumerate() {
                    if self.equal(item, &unwanted)? {
                        left.remove(index);
                        break;
                    }
                }
                list(left)
            }
            "shuffle" => {
                let mut items = args.list()?.to_vec();
                for index in (1..items.len()).rev() {
                    let other = self.random(0, index as i64) as usize;
                    items.swap(index, other);
                }
                list(items)
            }
            // A list in order, of itself or of a second one that goes with
            // it item by item
            "sort" => {
                let items = args.list()?;
                let keys = if args.values.len() > 0 { args.list()? } else { items.clone() };
                if keys.len() != items.len() {
                    return fault("@sort needs as many things to sort by as there are to sort");
                }
                let mut numbered = Vec::new();
                for (key, item) in keys.iter().zip(items.iter()) {
                    numbered.push(match key {
                        Value::Number(n) => ((*n, String::new()), item.clone()),
                        Value::Text(_) | Value::Quote { .. } => ((0, self.render(key)?.to_lowercase()), item.clone()),
                        _ => return fault(format!("only numbers and texts can be put in order, and this has a {}", key.type_name())),
                    });
                }
                let is_number = |v: &Value| matches!(v, Value::Number(_));
                if keys.iter().any(is_number) && !keys.iter().all(is_number) {
                    return fault("numbers and texts can't be put in order together");
                }
                numbered.sort_by(|a, b| a.0.cmp(&b.0));
                list(numbered.into_iter().map(|(_, item)| item).collect())
            }
            "reverse" => list(args.list()?.iter().rev().cloned().collect()),
            "item" => {
                let items = args.list()?;
                let index = args.number()?;
                Ok(usize::try_from(index - 1).ok().and_then(|i| items.get(i).cloned()).unwrap_or(Value::Nothing))
            }
            "from" => {
                let items = args.list()?;
                let index = args.number()?.max(1) as usize - 1;
                list(items.iter().skip(index).cloned().collect())
            }
            "contains" => {
                let (items, wanted) = (args.list()?, args.next()?);
                for item in items.iter() {
                    if self.equal(item, &wanted)? {
                        return truth(true);
                    }
                }
                truth(false)
            }

            "indefinite" => Ok(Value::Text(english::indefinite(&args.text(self)?).into())),
            "english-list" => {
                let items = args.list()?;
                let mut texts = Vec::new();
                for item in items.iter() {
                    texts.push(self.render(item)?);
                }
                let and = if args.values.len() > 0 { args.text(self)? } else { "and".into() };
                Ok(Value::Text(english::list(&texts, &and).into()))
            }
            "capital" => Ok(Value::Text(english::capital(&args.text(self)?).into())),

            "variable" => {
                let name = plain_name(&args.text(self)?);
                let value = args.next()?;
                match self.world.names.get(&name) {
                    Some(Entity::Variable(_)) => {}
                    Some(_) => return fault(format!("\"{name}\" is already something else")),
                    None => {
                        self.world.variables.push(value);
                        let id = self.world.variables.len() as u32 - 1;
                        Rc::make_mut(&mut self.world.names).insert(name, Entity::Variable(id));
                    }
                }
                Ok(Value::Nothing)
            }
            "property" => {
                let name = plain_name(&args.text(self)?);
                match self.world.names.get(&name) {
                    Some(Entity::Property(id)) => Ok(Value::Property(*id)),
                    Some(_) => fault(format!("\"{name}\" is already something else, so it can't be a property too")),
                    None => {
                        Rc::make_mut(&mut self.world.properties).push(name.clone());
                        let id = self.world.properties.len() as u32 - 1;
                        Rc::make_mut(&mut self.world.names).insert(name, Entity::Property(id));
                        Ok(Value::Property(id))
                    }
                }
            }
            "object" => {
                let written = args.text(self)?;
                let name = plain_name(&written);
                match self.world.names.get(&name) {
                    Some(Entity::Object(id)) => Ok(Value::Object(*id)),
                    // `count is a random number...` tells a variable
                    // something, and declares nothing
                    Some(Entity::Variable(_)) => Ok(Value::Nothing),
                    Some(_) => fault(format!("\"{name}\" is already a property, so it can't be a thing too")),
                    None => {
                        let words: Vec<&str> = written.split_whitespace().collect();
                        let has_article = name.split(' ').count() < words.len();
                        let shown = words[has_article as usize..].join(" ");
                        let id = self.create(&shown, !has_article);
                        Rc::make_mut(&mut self.world.names).insert(name, Entity::Object(id));
                        Ok(Value::Object(id))
                    }
                }
            }
            "create" => {
                let kind = args.object()?;
                let name = self.world.objects[kind as usize].name.clone();
                self.before_change()?;
                let id = self.create(&name, false);
                self.world.object_mut(id).parent = Some(kind);
                self.created(id)?;
                Ok(Value::Object(id))
            }
            "become" => {
                let (object, kind) = (args.object()?, args.object()?);
                if self.world.is_a(kind, object) {
                    return fault("a thing can't be a kind of itself");
                }
                self.before_change()?;
                self.world.object_mut(object).parent = Some(kind);
                self.changed(Read::Kind(object))?;
                Ok(Value::Object(object))
            }
            "is-a" => match (args.next()?, args.next()?) {
                (Value::Object(object), Value::Object(kind)) => {
                    self.looked_up(object, None);
                    truth(self.world.is_a(object, kind))
                }
                _ => truth(false),
            },
            "instances" => {
                let kind = args.object()?;
                self.looked_at(Read::Things);
                let all = 0..self.world.objects.len() as u32;
                list(all.filter(|id| *id != kind && self.world.is_a(*id, kind)).map(Value::Object).collect())
            }
            "kind-of" => {
                let object = args.object()?;
                self.looked_at(Read::Kind(object));
                Ok(self.world.objects[object as usize].parent.map_or(Value::Nothing, Value::Object))
            }
            "reference" => match args.next()? {
                Value::Variable(id) => Ok(Value::Place(Place::Variable(id))),
                place @ Value::Place(Place::Cell(_)) => Ok(place),
                Value::Object(object) => {
                    let key = match args.next()? {
                        Value::Property(id) => id,
                        Value::Object(id) => OBJECT_KEYS + id,
                        _ => return fault("that isn't a property"),
                    };
                    Ok(Value::Place(Place::Property(object, key)))
                }
                Value::Nothing => fault("nothing has no properties"),
                _ => fault("only things have properties"),
            },
            "get" => {
                let place = args.place()?;
                self.get(place)
            }
            "set" => {
                let place = args.place()?;
                let value = args.next()?;
                if let Place::Cell(id) = place {
                    let Some(kept) = Rc::make_mut(&mut self.world.cells).get_mut(&id) else {
                        return fault("this was made by let in a block that has ended");
                    };
                    *kept = value.clone();
                    return Ok(value);
                }
                self.before_change()?;
                match place {
                    Place::Cell(_) => {}
                    Place::Variable(id) => {
                        self.world.variables[id as usize] = value.clone();
                        self.changed(Read::Variable(id))?;
                    }
                    Place::Property(object, key) => {
                        self.world.object_mut(object).props.insert(key, value.clone());
                        self.changed(Read::Property(object, key))?;
                    }
                }
                Ok(value)
            }
            "has" => match args.place()? {
                Place::Property(object, key) => {
                    self.looked_up(object, Some(key));
                    truth(self.world.property(object, key).is_some())
                }
                Place::Variable(_) | Place::Cell(_) => truth(true),
            },
            "move" => {
                let object = args.object()?;
                let to = match args.next()? {
                    Value::Nothing => None,
                    Value::Object(id) => Some(id),
                    _ => return fault("things can only be moved into things"),
                };
                let mut at = to;
                while let Some(id) = at {
                    if id == object {
                        return fault(format!("the {} can't be put inside itself", self.world.objects[object as usize].name));
                    }
                    at = self.world.objects[id as usize].location;
                }
                self.before_change()?;
                let from = std::mem::replace(&mut self.world.object_mut(object).location, to);
                if from != to && self.world.watching {
                    self.world.arrivals += 1;
                    self.world.object_mut(object).arrived = self.world.arrivals;
                }
                self.changed(Read::Location(object))?;
                for holder in [from, to].into_iter().flatten() {
                    self.changed(Read::Contents(holder))?;
                }
                Ok(Value::Nothing)
            }
            "location" => match args.next()? {
                Value::Object(id) => {
                    self.looked_at(Read::Location(id));
                    Ok(self.world.objects[id as usize].location.map_or(Value::Nothing, Value::Object))
                }
                _ => Ok(Value::Nothing),
            },
            // The latest to arrive first, and then what has been there from
            // the start, in the order it was written
            "contents" => {
                let holder = args.next()?;
                let Value::Object(holder) = holder else { return list(Vec::new()) };
                self.looked_at(Read::Contents(holder));
                let inside = self.world.objects.iter().enumerate().filter(|(_, o)| o.location == Some(holder));
                let mut inside: Vec<(u64, u32)> = inside.map(|(id, o)| (o.arrived, id as u32)).collect();
                inside.sort_by_key(|(arrived, _)| std::cmp::Reverse(*arrived));
                list(inside.into_iter().map(|(_, id)| Value::Object(id)).collect())
            }
            "it" => Ok(self.world.it.clone().unwrap_or(Value::Nothing)),
            "set-it" => {
                let object = args.object()?;
                self.world.it = Some(Value::Object(object));
                Ok(Value::Object(object))
            }
            "name" => {
                let object = args.object()?;
                self.looked_at(Read::Name(object));
                Ok(Value::Text(self.world.objects[object as usize].name.as_str().into()))
            }
            "proper" => {
                let object = args.object()?;
                truth(self.world.objects[object as usize].proper)
            }
            "rename" => {
                let object = args.object()?;
                let name = args.text(self)?;
                // Whether it is a proper name stays as it was, if not said
                let proper = args.values.next().map(|proper| self.truth(&proper));
                self.before_change()?;
                let renamed = self.world.object_mut(object);
                renamed.name = name;
                renamed.proper = proper.unwrap_or(renamed.proper);
                self.changed(Read::Name(object))?;
                Ok(Value::Nothing)
            }
            "alias" => {
                let object = args.object()?;
                let alias = args.text(self)?;
                self.world.object_mut(object).aliases.push(alias);
                Ok(Value::Nothing)
            }
            "action-called" => {
                let word = args.text(self)?;
                match self.world.names.get(&english::gerund(&word)) {
                    Some(Entity::Object(id)) => Ok(Value::Object(*id)),
                    _ => fault(format!("there is no action called {}, for \"{word}\"", english::gerund(&word))),
                }
            }
            "random" => {
                let (low, high) = (args.number()?, args.number()?);
                if high < low {
                    return fault(format!("there are no numbers from {low} to {high}"));
                }
                Ok(Value::Number(self.random(low, high)))
            }

            "command" => {
                let pattern = args.text(self)?;
                let body = args.next()?;
                let elems = parse_pattern(&chars(&pattern), true).or_else(fault)?;
                self.add_def(Def {
                    group: "command".into(),
                    level: OPEN,
                    head: pattern.to_lowercase(),
                    elems,
                    guard: None,
                    body: Body::Packet(body),
                    file: "a command".into(),
                    line: 0,
                    compiled: Default::default(),
                }, true).or_else(fault)?;
                Ok(Value::Nothing)
            }
            "use" => {
                let file = args.text(self)?;
                self.use_file(file.trim()).map(|_| Value::Nothing).or_else(fault)
            }
            "compile" => {
                let text = args.text(self)?;
                Ok(Value::Stream(Rc::new(self.read_source(&text))))
            }
            "execute" => match args.next()? {
                Value::Stream(stream) => self.execute(stream),
                _ => fault("only a stream can be executed; compile text first"),
            },
            "retry" => {
                let report = args.list()?;
                let answer = args.next()?;
                let (Some(Value::Number(from)), Some(Value::Number(to)), Some(Value::Stream(stream))) = (report.get(4), report.get(5), report.get(6)) else {
                    return fault("that isn't a report of a line");
                };
                let mut stream = stream.to_vec();
                let symbol = self.world.symbol(answer);
                stream.splice(*from as usize..*to as usize, [symbol]);
                self.execute(stream)
            }

            "verb" => {
                let written = args.text(self)?;
                let named = self.host("object", vec![Value::Text(written.as_str().into())])?;
                if let Value::Object(id) = named {
                    Rc::make_mut(&mut self.world.verbs).insert(plain_name(&written), id);
                }
                Ok(named)
            }
            "about" => {
                let (it, packet) = (args.next()?, args.next()?);
                self.run_about(it, packet)
            }
            "call" => {
                let name = plain_name(&args.text(self)?);
                let it = self.world.it.clone().unwrap_or(Value::Nothing);
                self.named.insert(name.into(), it);
                truth(true)
            }
            "find" => {
                let (items, test) = (args.list()?, args.next()?);
                for item in items.iter() {
                    let result = self.run_about(item.clone(), test.clone())?;
                    if self.truth(&result) {
                        return Ok(item.clone());
                    }
                }
                Ok(Value::Nothing)
            }
            // Each way a condition could be true, as a list of what a
            // variable would be and what @mark says, or nothing for either
            "moments" => {
                let condition = args.code()?;
                let Place::Variable(variable) = args.place()? else { return fault("@moments only knows about variables") };
                let term = self.requirements(&condition);
                let or_nothing = |v: Option<Value>| v.unwrap_or(Value::Nothing);
                let moments = logic::moments(&term, variable).into_iter();
                list(moments.map(|(value, mark)| Value::List(Rc::new(vec![or_nothing(value), or_nothing(mark)]))).collect())
            }
            // The same variable in what a condition says has been done
            "pasts" => {
                let condition = args.code()?;
                let Place::Variable(variable) = args.place()? else { return fault("@pasts only knows about variables") };
                let term = self.requirements(&condition);
                let mut found = Vec::new();
                logic::pasts(&term, variable, &mut found);
                list(found)
            }
            // Always true: a sign for @moments to find
            "mark" => truth(true),

            "turn" => Ok(Value::Number(self.world.turn)),
            // Something was tried, or done: the first is whether it worked
            "did" => {
                let worked = args.next()?;
                let what = args.list()?.to_vec();
                let turn = self.world.turn;
                self.before_change()?;
                let deeds = Rc::make_mut(&mut self.world.deeds);
                let mut deed = match deeds.iter().rposition(|d| d.what == what) {
                    Some(at) => deeds.remove(at),
                    None => Deed { what, tried: turn, done: None },
                };
                deed.tried = turn;
                if matches!(worked, Value::Bool(true)) {
                    deed.done = Some(turn);
                }
                deeds.push(deed);
                self.changed(Read::Past)?;
                Ok(Value::Nothing)
            }
            "recall" => {
                let which = args.text(self)?;
                let (since, places, test) = (args.number()?, args.list()?, args.next()?);
                truth(self.recall(which == "tried", since, &places, &test)?)
            }
            // Whether a condition is true, and what is being done now is
            // one of the things that it says has been done
            "freshly" => {
                let test = args.code()?;
                // Where only one thing has to have been done, it can only
                // be this one, so there is no need to go through the rest
                let one = logic::most_recalled(&self.requirements(&test)) <= 1;
                let outer = std::mem::replace(&mut self.struck, false);
                let outer_only = std::mem::replace(&mut self.only_current, one);
                let result = self.eval(&test.node, &test.env);
                self.only_current = outer_only;
                let struck = std::mem::replace(&mut self.struck, outer);
                truth(self.truth(&result?) && struck)
            }
            "was-so" => {
                let Value::Object(object) = args.next()? else { return fault("only things are remembered, so nothing else can be asked what it was") };
                let (index, since) = (args.number()?, args.number()?);
                truth(self.was_so(index as usize, object, since)?)
            }
            "past-of" => {
                let (action, word) = (args.object()?, args.text(self)?);
                Rc::make_mut(&mut self.world.verbs).insert(format!("has {}", plain_name(&word)), action);
                Ok(Value::Nothing)
            }
            "implies" => {
                let (a, b) = (args.code()?, args.code()?);
                let (a, b) = (self.requirements(&a), self.requirements(&b));
                truth(logic::implies(&self.world, &a, &b))
            }
            "follow" => {
                let rules = args.list()?;
                let general_first = args.next()?;
                let general_first = self.truth(&general_first);
                truth(self.follow(&rules, general_first)?)
            }
            "watch" | "watch-each" => {
                let (test, body) = (args.next()?, args.next()?);
                self.watch(test, body, name == "watch-each")?;
                Ok(Value::Nothing)
            }
            "begin-watching" => {
                self.world.watching = true;
                Ok(Value::Nothing)
            }

            "print" | "print-on" => {
                let value = args.next()?;
                let mut out = String::new();
                self.render_into(&value, &mut out, true)?;
                self.out.push_str(&out);
                if name == "print" {
                    self.out.push('\n');
                }
                Ok(Value::Nothing)
            }
            "fix-dice" => {
                self.world.fixed_dice = true;
                Ok(Value::Nothing)
            }
            "begin-turn" => {
                self.turned = true;
                self.world.turn += 1;
                self.sweep();
                Ok(Value::Nothing)
            }
            "undo" => Err(Signal::Host(Request::Undo)),
            "restart" => Err(Signal::Host(Request::Restart)),
            "quit" => Err(Signal::Host(Request::Quit)),
            "save" => Err(Signal::Host(Request::Save)),
            "restore" => Err(Signal::Host(Request::Restore)),
            _ => fault(format!("there is no host call @{name}")),
        }
    }

    fn create(&mut self, name: &str, proper: bool) -> u32 {
        self.world.objects.push(Rc::new(Object { name: name.into(), proper, ..Object::default() }));
        self.world.objects.len() as u32 - 1
    }
}

/// The arguments of a host call, taken in order.
struct Args<'a> {
    name: &'a str,
    values: std::vec::IntoIter<Value>,
}

impl Args<'_> {
    fn next(&mut self) -> Outcome {
        self.values.next().ok_or_else(|| Signal::Fault(format!("@{} needs more than that", self.name)))
    }

    fn wrong<T>(&self, wanted: &str, got: &Value) -> Result<T, Signal> {
        let got = match got {
            Value::Nothing => "nothing",
            Value::Bool(_) => "a bool",
            Value::Number(_) => "a number",
            Value::Text(_) | Value::Quote { .. } => "text",
            Value::Code(_) => "a packet",
            Value::Object(_) => "a thing",
            Value::Property(_) => "a property",
            Value::Variable(_) | Value::Place(_) | Value::Cell(_) => "a place",
            Value::List(_) => "a list",
            Value::Stream(_) => "a stream",
        };
        fault(format!("@{} needs {wanted} and was given {got}", self.name))
    }

    fn number(&mut self) -> Result<i64, Signal> {
        match self.next()? {
            Value::Number(number) => Ok(number),
            other => self.wrong("a number", &other),
        }
    }

    fn object(&mut self) -> Result<u32, Signal> {
        match self.next()? {
            Value::Object(id) => Ok(id),
            other => self.wrong("a thing", &other),
        }
    }

    fn code(&mut self) -> Result<Rc<Code>, Signal> {
        match self.next()? {
            Value::Code(code) => Ok(code),
            other => self.wrong("a packet", &other),
        }
    }

    fn list(&mut self) -> Result<Rc<Vec<Value>>, Signal> {
        match self.next()? {
            Value::List(items) => Ok(items),
            Value::Nothing => Ok(Rc::new(Vec::new())),
            other => self.wrong("a list", &other),
        }
    }

    fn place(&mut self) -> Result<Place, Signal> {
        match self.next()? {
            Value::Place(place) => Ok(place),
            other => self.wrong("a place", &other),
        }
    }

    fn text(&mut self, vm: &mut Vm) -> Result<String, Signal> {
        let value = self.next()?;
        vm.render(&value)
    }
}
