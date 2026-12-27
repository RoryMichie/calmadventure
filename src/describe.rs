//! Values, patterns and code as they would be written in source, or as near
//! as can be, for someone looking into a game. What code was matched with is
//! put back where the holes of its patterns are. A story packed for play has
//! had some of its patterns taken out, and then what it does is written as
//! host calls.

use crate::code::Code;
use crate::host::HostCall;
use crate::pattern::{char_of, hole_at};
use crate::world::*;
use std::collections::HashMap;

/// Deeper than this and code is only dots.
const DEEPEST: usize = 12;
const MOST_ITEMS: usize = 8;

pub struct Describer<'a> {
    world: &'a World,
    variables: HashMap<u32, &'a str>,
}

/// Something on one line, and no longer than anyone would want to hear.
pub fn cut(text: &str, most: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= most {
        return line;
    }
    format!("{}...", line.chars().take(most).collect::<String>().trim_end())
}

impl<'a> Describer<'a> {
    pub fn new(world: &'a World) -> Describer<'a> {
        let variables = world.names.iter().filter_map(|(name, entity)| if let Entity::Variable(id) = entity { Some((*id, name.as_str())) } else { None });
        Describer { world, variables: variables.collect() }
    }

    pub fn thing(&self, id: u32) -> String {
        self.world.objects.get(id as usize).map_or_else(|| "nobody".into(), |o| o.name.clone())
    }

    /// The name of a variable. What a story keeps for itself has none.
    pub fn variable(&self, id: u32) -> Option<&'a str> {
        self.variables.get(&id).copied()
    }

    pub fn property(&self, key: u32) -> String {
        match key.checked_sub(OBJECT_KEYS) {
            Some(id) => self.thing(id),
            None => self.world.properties.get(key as usize).cloned().unwrap_or_default(),
        }
    }

    /// A value, on one line.
    pub fn value(&self, value: &Value) -> String {
        self.short(value, 0)
    }

    fn short(&self, value: &Value, depth: usize) -> String {
        match value {
            Value::Nothing => "nothing".into(),
            Value::Bool(truth) => truth.to_string(),
            Value::Number(number) => number.to_string(),
            Value::Text(text) if text.trim().is_empty() => "blank".into(),
            Value::Text(text) => text.to_string(),
            Value::Quote { parts, .. } => {
                let text = self.quote(parts, depth);
                if text.trim().is_empty() { "blank".into() } else { text }
            }
            Value::Code(code) => self.code(code, depth),
            Value::Object(id) => self.thing(*id),
            Value::Property(id) => self.property(*id),
            Value::Variable(id) => self.variable(*id).map_or_else(|| "unnamed".into(), str::to_string),
            Value::Place(place) => self.place(place),
            Value::List(items) if items.is_empty() => "empty".into(),
            Value::List(items) => {
                let mut all: Vec<String> = items.iter().take(MOST_ITEMS).map(|item| self.short(item, depth + 1)).collect();
                if items.len() > MOST_ITEMS {
                    all.push(format!("and {} more", items.len() - MOST_ITEMS));
                }
                let all = all.join(", ");
                if depth > 0 { format!("({all})") } else { all }
            }
            Value::Stream(stream) => show(self.world, stream),
            Value::Cell(_) => "something made by let".into(),
        }
    }

    fn place(&self, place: &Place) -> String {
        match place {
            Place::Variable(id) => self.variable(*id).unwrap_or("unnamed").into(),
            Place::Property(thing, key) => format!("{} of {}", self.property(*key), self.thing(*thing)),
            Place::Link(from, key, to) => format!("the {} link from {} to {}", self.property(*key), self.thing(*from), self.thing(*to)),
            Place::Cell(_) => "something made by let".into(),
        }
    }

    /// What is between the quotation marks of a template.
    pub fn quote(&self, parts: &Items, depth: usize) -> String {
        let part = |part: &Value| match part {
            Value::Text(text) => text.replace('\\', "\\\\").replace('"', "\\\"").replace('[', "\\["),
            Value::Number(number) => number.to_string(),
            Value::Code(code) => format!("[{}]", self.code(code, depth + 1)),
            Value::List(items) | Value::Quote { parts: items, .. } => self.quote(items, depth + 1),
            other => format!("[{}]", self.short(other, depth + 1)),
        };
        parts.iter().map(part).collect()
    }

    pub fn code(&self, code: &Code, depth: usize) -> String {
        self.node(&code.read(Some(self.world)), &code.env, depth)
    }

    /// Matched code. What is in a hole is put where it is used, if there is
    /// anything in it.
    pub fn node(&self, node: &Node, env: &Env, depth: usize) -> String {
        if depth > DEEPEST {
            return "...".into();
        }
        let within = |node: &Node| self.node(node, env, depth + 1);
        let all = |nodes: &[std::rc::Rc<Node>], between: &str| nodes.iter().map(|n| within(n)).collect::<Vec<_>>().join(between);
        match node {
            Node::Literal(value @ (Value::Text(_) | Value::Quote { .. })) => {
                let text = if let Value::Quote { parts, .. } = value { self.quote(parts, depth) } else { self.quote(&[value.clone()].into(), depth) };
                format!("\"{text}\"")
            }
            Node::Literal(value) => self.short(value, depth),
            Node::Object(id) => self.thing(*id),
            Node::Variable(id) => self.short(&Value::Variable(*id), depth),
            Node::Local(name) | Node::Packet(name) | Node::Passed(name) => match look_up(env, name) {
                Some(value @ (Value::Text(_) | Value::Quote { .. })) => self.node(&Node::Literal(value.clone()), env, depth + 1),
                Some(value) if !matches!(value, Value::Cell(_)) => self.short(value, depth + 1),
                _ => name.to_string(),
            },
            Node::Place(name) => name.to_string(),
            // What `return` needs isn't something anyone wrote
            Node::Block(nodes) if matches!(nodes[..], [ref exit, _] if matches!(&**exit, Node::Let(name, _) if *name == crate::leaving::exit())) => self.node(&nodes[1], env, depth),
            Node::Host { name: HostCall::CatchReturn, args } if args.len() == 2 => self.node(&args[1], env, depth),
            Node::Block(nodes) => all(nodes, "; "),
            Node::List(nodes) => all(nodes, ", "),
            Node::Line(_, inner) | Node::Named(_, inner) | Node::Deferred(_, inner) => self.node(inner, env, depth),
            Node::Packed(inner) | Node::Again(inner) | Node::Later(inner) | Node::Once(inner) => self.node(inner, env, depth),
            // The pattern that made it has the name in it, and says it better
            Node::Let(_, inner) if self.names(inner) => within(inner),
            Node::Let(name, inner) => format!("let {name} be {}", within(inner)),
            Node::Choice { options, .. } => all(options, ", or "),
            Node::Host { name: HostCall::Template, args } => format!("\"{}\"", args.iter().map(|arg| self.text_of(arg, env, depth + 1)).collect::<String>()),
            // What is asked is the plainest way of saying what is so
            Node::Host { name: HostCall::Fact | HostCall::Deed | HostCall::BeginFrom | HostCall::Peek | HostCall::AddressOf | HostCall::Run, args } if !args.is_empty() => within(&args[0]),
            Node::Host { name, args } => format!("@{}({})", name.name(), all(args, ", ")),
            Node::Call { def, args } => self.call(*def, &|hole| {
                let (_, Arg::Run(node) | Arg::Unrun(node)) = args.iter().find(|(name, _)| name == hole)?;
                let known = &self.world.defs[*def];
                if known.group == Name::from("text-part") || self.is_quote(*def) {
                    return Some(self.text_of(node, env, depth + 1));
                }
                // Words are only a quote to what is given them
                let is_words = known.elems.iter().any(|e| matches!(e, Elem::Hole { name, kind } if name == hole && !matches!(kind, Kind::Group { .. })));
                match &**node {
                    Node::Literal(Value::Text(text)) if is_words => Some(text.to_string()),
                    node => Some(within(node)),
                }
            }),
        }
    }

    /// Whether this is a call of a pattern that names something, as
    /// `let (name: local) be (value)` does.
    fn names(&self, node: &Node) -> bool {
        match node {
            Node::Line(_, inner) | Node::Named(_, inner) | Node::Deferred(_, inner) => self.names(inner),
            Node::Call { def, .. } => self.world.defs[*def].elems.iter().any(|elem| matches!(elem, Elem::Hole { kind: Kind::Local, .. })),
            _ => false,
        }
    }

    /// Whether a pattern is a whole quote, as `"(parts: many text-part)"`
    /// is, so that what is in it is only text.
    fn is_quote(&self, def: usize) -> bool {
        let mark = ['"' as Sym];
        matches!(&self.world.defs[def].elems[..], [Elem::Literal(open), .., Elem::Literal(close)] if *open == mark && *close == mark)
    }

    /// The same as `node`, within a quote.
    fn text_of(&self, node: &Node, env: &Env, depth: usize) -> String {
        match node {
            _ if depth > DEEPEST => "...".into(),
            Node::Literal(value) => self.quote(&[value.clone()].into(), depth),
            Node::List(nodes) => nodes.iter().map(|n| self.text_of(n, env, depth + 1)).collect(),
            Node::Again(inner) | Node::Later(inner) | Node::Once(inner) | Node::Line(_, inner) => self.text_of(inner, env, depth),
            Node::Call { def, .. } if self.world.defs[*def].group == Name::from("text-part") => self.node(node, env, depth),
            Node::Packed(inner) => format!("[{}]", self.node(inner, env, depth)),
            node => format!("[{}]", self.node(node, env, depth)),
        }
    }

    /// A pattern with its holes filled in. One that `fill` gives nothing for
    /// is left as it is.
    pub fn call(&self, def: usize, fill: &dyn Fn(&Name) -> Option<String>) -> String {
        let Some(known) = self.world.defs.get(def) else { return format!("definition {def}") };
        if !known.elems.is_empty() {
            return self.elems(&known.elems, fill);
        }
        if known.head.is_empty() {
            return format!("definition {def}");
        }
        // Only what it was called is left. The holes are still in that
        let head = chars(&known.head);
        let mut out = String::new();
        let mut at = 0;
        while at < head.len() {
            if let Some((name, _, end)) = hole_at(&head, at, '(', ')') {
                out.push_str(&fill(&name.as_str().into()).unwrap_or(format!("({name})")));
                at = end;
            } else {
                out.extend(char_of(head[at]));
                at += 1;
            }
        }
        out
    }

    /// The same, given what is in its holes in order.
    pub fn called(&self, def: usize, given: &[String]) -> String {
        let Some(known) = self.world.defs.get(def) else { return self.call(def, &|_| None) };
        // A new name is given as text, but nobody writes it with quotes
        let is_name = |hole: &Name| known.elems.iter().any(|elem| matches!(elem, Elem::Hole { name, kind: Kind::Local | Kind::Fresh } if name == hole));
        let fill = |hole: &Name| {
            let text = given.get(known.params.iter().position(|name| name == hole)?)?;
            Some(if is_name(hole) { text.trim_matches('"').into() } else { text.clone() })
        };
        // A command is easier to read without the marks at each end of it
        let words: Vec<Elem> = known.elems.iter().filter(|elem| !matches!(elem, Elem::Meta(_))).cloned().collect();
        if words.iter().all(|elem| *elem == Elem::Space) { self.call(def, &fill) } else { self.elems(&words, &fill).trim().into() }
    }

    fn elems(&self, elems: &[Elem], fill: &dyn Fn(&Name) -> Option<String>) -> String {
        let text = |syms: &[Sym]| syms.iter().filter_map(|c| char_of(*c)).collect::<String>();
        elems.iter().fold(String::new(), |mut out, elem| {
            let next = match elem {
                Elem::Literal(word) => text(word),
                Elem::Either(words) => words.first().map(|w| text(w)).unwrap_or_default(),
                Elem::Meta(sym) => show(self.world, &[*sym]),
                Elem::Space => " ".into(),
                Elem::Hole { kind: Kind::Memory | Kind::Exit, .. } => String::new(),
                Elem::Hole { name, .. } => fill(name).unwrap_or_else(|| format!("({name})")),
            };
            // What follows an if can begin with a comma
            if next.starts_with(", ") && out.ends_with(' ') {
                out.pop();
            }
            out + &next
        })
    }

    /// A pattern as it was written, kinds of hole and all.
    pub fn pattern(&self, def: usize) -> String {
        let Some(known) = self.world.defs.get(def) else { return format!("definition {def}") };
        if known.elems.is_empty() {
            return if known.head.is_empty() { format!("definition {def}") } else { known.head.clone() };
        }
        let text = |syms: &[Sym]| syms.iter().filter_map(|c| char_of(*c)).collect::<String>();
        known.elems.iter().map(|elem| match elem {
            Elem::Either(words) => words.iter().map(|w| text(w)).collect::<Vec<_>>().join("/"),
            Elem::Hole { name, kind } => match self.kind(kind).as_str() {
                "phrase" => format!("({name})"),
                kind => format!("({name}: {kind})"),
            },
            elem => self.elems(std::slice::from_ref(elem), &|_| None),
        }).collect()
    }

    /// Where something was written, with a comma before it to go after what
    /// it is.
    pub fn whence(&self, def: usize) -> String {
        match self.world.defs.get(def) {
            // One made as the story was read has no line of its own
            Some(def) if !def.file.is_empty() && def.line > 0 => format!(", {} line {}", def.file, def.line),
            _ => String::new(),
        }
    }

    /// What a hole takes, as it is written.
    pub fn kind(&self, kind: &Kind) -> String {
        let Kind::Group { group, unrun, binding, many, knowing, private, its, becoming, past, whose, denied, kept, once, returning, question, each, wants } = kind else {
            return match kind {
                Kind::RawExcept(except) => format!("raw except {}", show(self.world, except)),
                kind => format!("{kind:?}").to_lowercase(),
            };
        };
        let mut words: Vec<String> = Vec::new();
        for (is, word) in [
            (unrun, "closure"), (once, "once"), (returning, "returning"), (private, "private"), (kept, "kept"), (past, "past"), (becoming, "becoming"),
            (its, "its"), (whose, "whose"), (denied, "denied"), (many, "many"), (each, "each"),
        ] {
            if *is {
                words.push(word.into());
            }
        }
        match wants {
            Wants::Anything => {}
            Wants::List => words.push("list".into()),
            Wants::Object => words.push("object".into()),
            Wants::AboutIt => words.push("about".into()),
            Wants::Value => words.push("value".into()),
        }
        let is_phrase = &**group == "phrase";
        if matches!(wants, Wants::List | Wants::Object | Wants::Value) {
            // That is the last word of it
        } else if !is_phrase || words.is_empty() && !question || words.last().is_some_and(|w| w != "closure") && !question {
            words.push(group.to_string());
        }
        if *question {
            words.push("question".into());
        }
        match binding {
            Binding::Any => {}
            Binding::UpTo(level) => words.push(format!("up to {}", self.level(*level))),
            Binding::After(level) => words.push(format!("after {}", self.level(*level))),
        }
        words.extend(knowing.iter().map(|name| format!("using {name}")));
        words.join(" ")
    }

    fn level(&self, level: Level) -> String {
        let known = LEVELS.iter().find(|name| level_named(name, &self.world.levels) == Some(level)).map(|name| name.to_string());
        let added = || self.world.levels.iter().find(|(_, at)| **at == level).map(|(name, _)| name.clone());
        known.or_else(added).unwrap_or_else(|| level.to_string())
    }
}
