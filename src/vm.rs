//! The VM: runs matched code, and takes a stream, matches it against the
//! root patterns, and runs the result. It never hears of saying, typing
//! or taking; those are patterns the standard library makes from the host
//! calls below.

use crate::english;
use crate::matcher::*;
use crate::pattern::*;
use crate::world::*;
use std::path::PathBuf;
use std::rc::Rc;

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
    "map", "filter", "join", "count", "item", "contains", "from",
    // English
    "indefinite", "english-list", "capital",
    // The world
    "variable", "property", "object", "create", "become", "is-a", "instances", "kind-of", "reference", "get", "set", "has",
    "move", "location", "contents", "it", "set-it", "name", "proper", "rename", "alias", "action-called", "random",
    // Patterns and streams
    "command", "use", "compile", "execute", "retry",
    // The host
    "print", "print-on", "begin-turn", "undo", "restart", "quit", "save", "restore",
];

/// The host calls that would change a snapshot, so can't happen while
/// matching.
const WRITES: &[&str] = &[
    "variable", "property", "object", "create", "become", "set", "move", "set-it", "rename", "alias", "random", "command",
    "use", "undo", "restart", "quit", "save", "restore",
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
        }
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
            let mut lead = String::new();
            for elem in &self.world.defs[*i].elems {
                match elem {
                    Elem::Literal(text) => lead.extend(text.iter().filter_map(|c| char_of(*c))),
                    Elem::Space => lead.push(' '),
                    _ => break,
                }
            }
            let lead = lead.trim();
            !lead.is_empty() && words.strip_prefix(lead).is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
        })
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
    /// `#meta-misunderstood (report: symbol)`. The report is a list: the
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
            Node::Variable(id) => {
                let value = self.world.variables[*id as usize].clone();
                self.run(value)
            }
            Node::Local(name) => {
                let value = self.local(name, env)?;
                self.run(value)
            }
            Node::Packet(name) => self.local(name, env),
            Node::Block(nodes) => {
                let mut last = Value::Nothing;
                for node in nodes {
                    last = self.eval(node, env)?;
                }
                Ok(last)
            }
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
                            Node::Local(name) => self.local(name, env)?,
                            _ => Value::Code(Rc::new(Code { node: node.clone(), env: env.clone() })),
                        },
                    };
                    vars.push((name.clone(), value));
                }
                self.call(*def, vars)
            }
            Node::Host { name, args } => {
                if self.matching > 0 && WRITES.contains(&name.as_str()) {
                    return fault(format!("@{name} would change the world, which can't be done while working out what a line means"));
                }
                let mut values = Vec::with_capacity(args.len());
                for arg in args {
                    values.push(self.eval(arg, env)?);
                }
                self.host(name, values)
            }
            Node::Choice { .. } => fault("this could mean more than one thing"),
        }
    }

    fn local(&self, name: &str, env: &Env) -> Outcome {
        look_up(env, name).ok_or_else(|| Signal::Fault(format!("\"{name}\" has nothing in it here")))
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
            Node::Variable(_) | Node::Choice { .. } => false,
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
        Ok(reading.node)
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
            Value::Object(id) => out.push_str(&self.world.objects[*id as usize].name),
            Value::Property(id) => out.push_str(self.world.properties.get(*id as usize).map_or("exit", |p| p)),
            Value::Variable(id) => {
                let value = self.world.variables[*id as usize].clone();
                self.render_into(&value, out, saying)?;
            }
            Value::Code(_) => {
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
            Place::Variable(id) => {
                let value = self.world.variables[id as usize].clone();
                self.run(value)
            }
            Place::Property(object, property) => match self.world.property(object, property) {
                Some(code @ Value::Code(_)) => {
                    let outer = self.world.it.replace(Value::Object(object));
                    let result = self.run(code);
                    self.world.it = outer;
                    result
                }
                Some(Value::Quote { parts, it: None }) => Ok(Value::Quote { parts, it: Some(object) }),
                Some(value) => Ok(value),
                None => Ok(Value::Nothing),
            },
        }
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
                        let outer = self.world.it.replace(item.clone());
                        let result = self.run(body.clone());
                        self.world.it = outer;
                        result?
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
                let id = self.create(&name, false);
                self.world.object_mut(id).parent =Some(kind);
                Ok(Value::Object(id))
            }
            "become" => {
                let (object, kind) = (args.object()?, args.object()?);
                if self.world.is_a(kind, object) {
                    return fault("a thing can't be a kind of itself");
                }
                self.world.object_mut(object).parent =Some(kind);
                Ok(Value::Object(object))
            }
            "is-a" => match (args.next()?, args.next()?) {
                (Value::Object(object), Value::Object(kind)) => truth(self.world.is_a(object, kind)),
                _ => truth(false),
            },
            "instances" => {
                let kind = args.object()?;
                let all = 0..self.world.objects.len() as u32;
                list(all.filter(|id| *id != kind && self.world.is_a(*id, kind)).map(Value::Object).collect())
            }
            "kind-of" => {
                let object = args.object()?;
                Ok(self.world.objects[object as usize].parent.map_or(Value::Nothing, Value::Object))
            }
            "reference" => match args.next()? {
                Value::Variable(id) => Ok(Value::Place(Place::Variable(id))),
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
                match place {
                    Place::Variable(id) => self.world.variables[id as usize] = value.clone(),
                    Place::Property(object, key) => {
                        self.world.object_mut(object).props.insert(key, value.clone());
                    }
                }
                Ok(value)
            }
            "has" => match args.place()? {
                Place::Property(object, key) => truth(self.world.property(object, key).is_some()),
                Place::Variable(_) => truth(true),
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
                self.world.object_mut(object).location = to;
                Ok(Value::Nothing)
            }
            "location" => match args.next()? {
                Value::Object(id) => Ok(self.world.objects[id as usize].location.map_or(Value::Nothing, Value::Object)),
                _ => Ok(Value::Nothing),
            },
            "contents" => {
                let holder = args.next()?;
                let Value::Object(holder) = holder else { return list(Vec::new()) };
                let inside = self.world.objects.iter().enumerate().filter(|(_, o)| o.location == Some(holder));
                list(inside.map(|(id, _)| Value::Object(id as u32)).collect())
            }
            "it" => Ok(self.world.it.clone().unwrap_or(Value::Nothing)),
            "set-it" => {
                let object = args.object()?;
                self.world.it = Some(Value::Object(object));
                Ok(Value::Object(object))
            }
            "name" => {
                let object = args.object()?;
                Ok(Value::Text(self.world.objects[object as usize].name.as_str().into()))
            }
            "proper" => {
                let object = args.object()?;
                truth(self.world.objects[object as usize].proper)
            }
            "rename" => {
                let object = args.object()?;
                let name = args.text(self)?;
                self.world.object_mut(object).name = name;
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
                // splitmix64
                self.world.random = self.world.random.wrapping_add(0x9e37_79b9_7f4a_7c15);
                let mut z = self.world.random;
                z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
                z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
                z ^= z >> 31;
                let span = (high as i128 - low as i128 + 1) as u128;
                Ok(Value::Number((low as i128 + ((z as u128 * span) >> 64) as i128) as i64))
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
            "begin-turn" => {
                self.turned = true;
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
            Value::Variable(_) | Value::Place(_) => "a place",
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
