//! The host calls, `@name(...)`: everything the library is made from. Each
//! is one instruction of bytecode.

use crate::code::Code;
use crate::english;
use crate::logic;
use crate::matcher::plain_name;
use crate::pattern::parse_pattern;
use crate::vm::{fault, Mode, Outcome, Request, Signal, Vm};
use crate::watch::Read;
use crate::world::*;
use std::rc::Rc;

macro_rules! host_calls {
    ($($call:ident $name:literal,)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        #[repr(u8)]
        pub enum HostCall { $($call,)* }

        impl HostCall {
            pub const ALL: &'static [HostCall] = &[$(HostCall::$call,)*];

            pub fn name(self) -> &'static str {
                match self { $(HostCall::$call => $name,)* }
            }
        }
    };
}

// Their order is their numbers in a story file, so a change to it needs
// another version of `file::MAGIC`. `@closure(x)` is read by the matcher.
host_calls! {
    // Values
    Nothing "nothing", True "true", False "false", ParseNumber "parse-number", Template "template",
    CharFromCode "char-from-code", Render "render", ConcatText "concat-text", List "list", CurrentTokens "current-tokens",
    // Arithmetic and comparison
    Add "add", Subtract "subtract", Multiply "multiply", Divide "divide", Remainder "remainder", Less "less", Equal "equal",
    Not "not", Type "type",
    // Running
    If "if", While "while", Run "run", CatchStop "catch-stop", Stop "stop", Panic "panic", And "and", Or "or", Fact "fact",
    Deed "deed", Tell "tell",
    // Memory
    AddressOf "address-of", VariableAddress "variable-address", PropertyAddress "property-address", Peek "peek", Poke "poke",
    // Lists
    Append "append", Prepend "prepend", PopFirst "pop-first", Remove "remove", Flatten "flatten", Map "map",
    Filter "filter", ConcatLists "concat-lists", Count "count", Nth "nth", Contains "contains", SliceFrom "slice-from",
    Range "range", Without "without", Shuffle "shuffle", Sort "sort", Reverse "reverse",
    // English
    Indefinite "indefinite", EnglishList "english-list", Possessive "possessive",
    SingularVerb "singular-verb", PluralVerb "plural-verb", Mention "mention", Mentioned "mentioned", OnlyAsking "only-asking",
    // The world
    DeclareVariable "declare-variable", DeclareProperty "declare-property", DeclareObject "declare-object",
    DeclareIfSet "declare-if-set", DeclareVerb "declare-verb", DeclareInverse "declare-inverse", Instantiate "instantiate", SetClass "set-class",
    IsInstance "is-instance", Instances "instances", It "it", SetIt "set-it", Name "name",
    Proper "proper", Rename "rename", Alias "alias", Random "random",
    // Patterns and streams
    Match "match", Use "use", Tokenize "tokenize", Execute "execute", Retry "retry", SplitCommand "split-command",
    // Conditions, looked into as well as run
    WithIt "with-it", BindName "bind-name", Find "find", FindTriggers "find-triggers",
    FindPastTriggers "find-past-triggers", TriggerTag "trigger-tag", RunRules "run-rules", Watch "watch",
    WatchEach "watch-each", BeginWatching "begin-watching",
    // The past
    Turn "turn", RecordAction "record-action", SearchHistory "search-history", JustHappened "just-happened",
    WasTrueSince "was-true-since", PastOf "past-of",
    // The host
    PrintLine "print-line", Print "print", EndLine "end-line", BeginTurn "begin-turn", FixRandomSeed "fix-random-seed",
    Undo "undo", Restart "restart", Quit "quit", Save "save", Restore "restore",
    Input "input",
    // Inside text
    Characters "characters", Join "join", Uppercase "uppercase", Lowercase "lowercase",
    // Classes
    DeclareOwner "declare-owner", DeclarePlural "declare-plural",
}

use HostCall::*;

impl HostCall {
    pub fn of(name: &str) -> Option<HostCall> {
        HostCall::ALL.iter().copied().find(|call| call.name() == name)
    }

    /// Whether it says when its arguments run, and how. These are how
    /// telling something reaches what it is made of.
    pub fn is_form(self) -> bool {
        matches!(self, If | While | And | Or | Fact | Deed | Not | Run | Tell | CatchStop | AddressOf)
    }

    /// Whether it would change a snapshot, so can't happen while matching.
    pub fn writes(self) -> bool {
        matches!(
            self,
            DeclareVariable | DeclareIfSet | DeclareProperty | DeclareObject | DeclareVerb | DeclareInverse | Instantiate | SetClass | Poke | Append
                | Prepend | PopFirst | Remove | SetIt | Rename | Alias | Random | Shuffle | Match | Use | Watch | WatchEach
                | BeginWatching | RecordAction | PastOf | FixRandomSeed | Undo | Restart | Quit | Save | Restore | Input | DeclareOwner
                | DeclarePlural
        )
    }

    /// Whether it changes what is in a place, which may be one that `let`
    /// made and so no part of the world.
    pub fn changes_place(self) -> bool {
        matches!(self, Poke | Append | Prepend | PopFirst | Remove)
    }

    /// Whether it depends on nothing but what it is given.
    pub fn is_settled(self) -> bool {
        matches!(
            self,
            Nothing | True | False | ParseNumber | Template | CharFromCode | Render | ConcatText | List | Add | Subtract | Multiply
                | Divide | Remainder | Less | Equal | Not | Type | If | Run | ConcatLists | Count | Nth | Contains | SliceFrom
                | Indefinite | EnglishList | And | Or | Characters | Join | Uppercase | Lowercase
        )
    }

    /// Whether it only does something, so there is nothing to ask.
    pub fn only_does(self) -> bool {
        matches!(self, PrintLine | Print | EndLine | DeclareInverse | DeclareOwner | Alias | Rename | RecordAction | Match | Watch | WatchEach)
    }

    /// Whether it can be run in this way.
    pub fn can(self, mode: Mode) -> bool {
        match mode {
            Mode::Ask => true,
            // These only answer, so there is nothing to tell them
            Mode::Tell => !matches!(self, Less | Equal | Contains | IsInstance | Or | SearchHistory | WasTrueSince | JustHappened | Find),
            Mode::Untell => matches!(self, WithIt | Peek | Map),
        }
    }
}

/// Which of a host call's arguments are code. One that is just the name of
/// a hole is handed over as what the hole holds, and not run.
pub fn takes_code(call: HostCall, index: usize, count: usize) -> bool {
    match call {
        Map | Filter => index + 1 == count,
        Poke | WithIt | Find => index == 1,
        Match => index == 2,
        Type | FindTriggers | FindPastTriggers | JustHappened | SplitCommand => index == 0,
        Watch | WatchEach => true,
        SearchHistory => index == 3,
        _ => false,
    }
}

const MAX_RANGE: i64 = 1_000_000;

fn truth(truth: bool) -> Outcome {
    Ok(Value::Bool(truth))
}

fn list(items: Vec<Value>) -> Outcome {
    Ok(Value::list(items))
}

impl Vm {
    /// Take apart a command that was given several things: a list of each
    /// thing with a closure that does the command to it alone. It is nothing
    /// if the command was given one.
    fn split_command(&self, line: &Code) -> Outcome {
        let mut node = line.read(Some(&self.world));
        while let Node::Line(_, inner) = &*node {
            node = inner.clone();
        }
        let Node::Call { def, args } = &*node else { return Ok(Value::Nothing) };
        let holes = self.world.defs[*def].elems.iter().filter_map(|e| if let Elem::Hole { kind, .. } = e { Some(kind) } else { None });
        let Some(place) = holes.into_iter().position(|kind| matches!(kind, Kind::Group { each: true, .. })) else {
            return Ok(Value::Nothing);
        };
        let Some((_, Arg::Run(given))) = args.get(place) else { return Ok(Value::Nothing) };
        let (things, is_all) = match &**given {
            Node::List(things) => (things, false),
            Node::Once(inner) => match &**inner {
                Node::List(things) => (things, true),
                _ => return Ok(Value::Nothing),
            },
            _ => return Ok(Value::Nothing),
        };
        // Putting all in the box doesn't mean the box
        let elsewhere = |thing: &Rc<Node>| args.iter().enumerate().any(|(i, (_, Arg::Run(n) | Arg::Unrun(n)))| i != place && n == thing);
        let mut done: Vec<&Rc<Node>> = Vec::new();
        let mut split = Vec::new();
        for thing in things {
            let Node::Object(id) = **thing else { continue };
            if done.contains(&thing) || is_all && elsewhere(thing) {
                continue;
            }
            done.push(thing);
            let mut args = args.clone();
            args[place].1 = Arg::Run(thing.clone());
            let code = Code { env: line.env.clone(), knowing: line.knowing.clone(), ..Code::of(&Node::Call { def: *def, args }) };
            split.push(Value::list(vec![Value::Object(id), Value::Code(Rc::new(code))]));
        }
        list(split)
    }

    pub(crate) fn host(&mut self, call: HostCall, args: Vec<Value>, mode: Mode) -> Outcome {
        let mut args = Args { call, values: args.into_iter() };
        match call {
            Nothing => Ok(Value::Nothing),
            True => truth(true),
            False => truth(false),
            ParseNumber => {
                let text = args.next()?;
                let text = self.render(&text)?;
                text.trim().parse().map(Value::Number).or_else(|_| fault(format!("\"{text}\" is not a number I can hold")))
            }
            Template => Ok(Value::Quote { parts: args.list()?, it: None }),
            CharFromCode => {
                let code = args.number()?;
                let c = u32::try_from(code).ok().and_then(char::from_u32);
                c.map(|c| Value::Text(c.to_string().into())).ok_or_else(|| Signal::Fault(format!("{code} is not a character")))
            }
            Render => Ok(Value::Text(args.text(self)?.into())),
            ConcatText => {
                let mut out = String::new();
                while let Some(value) = args.values.next() {
                    out.push_str(&self.render(&value)?);
                }
                Ok(Value::Text(out.into()))
            }
            Characters => {
                let text = args.text(self)?;
                list(text.chars().map(|c| Value::Text(c.to_string().into())).collect())
            }
            Join => {
                let (items, between) = (args.list()?, args.text(self)?);
                let mut out = String::new();
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push_str(&between);
                    }
                    out.push_str(&self.render(item)?);
                }
                Ok(Value::Text(out.into()))
            }
            Uppercase => Ok(Value::Text(args.text(self)?.to_uppercase().into())),
            Lowercase => Ok(Value::Text(args.text(self)?.to_lowercase().into())),
            List => list(args.values.collect()),
            CurrentTokens => Ok(Value::Stream(self.stream.clone())),

            Add | Subtract | Multiply | Divide | Remainder => {
                let (a, b) = (args.number()?, args.number()?);
                let result = match call {
                    Add => a.checked_add(b),
                    Subtract => a.checked_sub(b),
                    Multiply => a.checked_mul(b),
                    _ if b == 0 => return fault("you can't divide by zero"),
                    Divide => a.checked_div(b),
                    _ => a.checked_rem(b),
                };
                result.map(Value::Number).ok_or_else(|| Signal::Fault("that number is too big".into()))
            }
            Less => truth(args.number()? < args.number()?),
            Equal => {
                let (a, b) = (args.next()?, args.next()?);
                truth(self.equal(&a, &b)?)
            }
            Type => Ok(Value::Text(args.next()?.type_name().into())),

            Stop => Err(Signal::Stop),
            Panic => fault(args.text(self)?),
            If | While | And | Or | Fact | Deed | Not | Run | Tell | CatchStop | AddressOf => fault(format!("@{} has to be run as a form", call.name())),

            Map | Filter => {
                let items = args.list()?;
                // With no name for the item, it is `it`
                let hole: Option<crate::name::Name> = if args.values.len() > 1 { Some(plain_name(&args.text(self)?).into()) } else { None };
                let body = args.next()?;
                let mut out = Vec::new();
                let mode = if call == Map { mode } else { Mode::Ask };
                for item in items.iter() {
                    let result = if let Some(hole) = &hole {
                        self.run_with(&body, hole, item.clone(), mode)?
                    } else {
                        self.run_about(item.clone(), body.clone(), mode)?
                    };
                    if call == Map {
                        out.push(result);
                    } else if self.truth(&result) {
                        out.push(item.clone());
                    }
                }
                list(out)
            }
            ConcatLists => {
                let mut out = Vec::new();
                while args.values.len() > 0 {
                    out.extend(args.list()?.iter().cloned());
                }
                list(out)
            }
            // These change the list in a place, without copying it
            Append | Prepend => {
                let (place, value) = (args.place()?, args.next()?);
                let front = call == Prepend;
                self.change_list(place, call, |items| if front { items.push_front(value) } else { items.push_back(value) })?;
                Ok(Value::Nothing)
            }
            PopFirst => {
                let place = args.place()?;
                match self.change_list(place, call, |items| items.pop_front())? {
                    Some(first) => self.run(first),
                    None => fault("there is nothing left to draw"),
                }
            }
            Remove => {
                let (place, unwanted) = (args.place()?, args.next()?);
                // Comparing can run code, so it is done before the change
                let items = Args::of(call, vec![self.get(place)?]).list()?;
                let mut found = None;
                for (index, item) in items.iter().enumerate() {
                    if self.equal(item, &unwanted)? {
                        found = Some(index);
                        break;
                    }
                }
                drop(items);
                if let Some(index) = found {
                    self.change_list(place, call, |items| items.remove(index))?;
                }
                Ok(Value::Nothing)
            }
            // A list of lists as one
            Flatten => {
                let mut out = Vec::new();
                for item in args.list()?.iter() {
                    match item {
                        Value::List(items) => out.extend(items.iter().cloned()),
                        Value::Nothing => {}
                        other => return args.wrong("lists", other),
                    }
                }
                list(out)
            }
            Count => Ok(Value::Number(args.list()?.len() as i64)),
            Range => {
                let (low, high) = (args.number()?, args.number()?);
                if high.saturating_sub(low) >= MAX_RANGE {
                    return fault(format!("{low} to {high} is too many numbers for a list"));
                }
                list((low..=high).map(Value::Number).collect())
            }
            // A list without the first of its items that is something
            Without => {
                let (items, unwanted) = (args.list()?, args.next()?);
                let mut left: Vec<Value> = items.iter().cloned().collect();
                for (index, item) in items.iter().enumerate() {
                    if self.equal(item, &unwanted)? {
                        left.remove(index);
                        break;
                    }
                }
                list(left)
            }
            Shuffle => {
                let mut items: Vec<Value> = args.list()?.iter().cloned().collect();
                for index in (1..items.len()).rev() {
                    let other = self.random(0, index as i64) as usize;
                    items.swap(index, other);
                }
                list(items)
            }
            // A list in order, of itself or of a second one that goes with
            // it item by item
            Sort => {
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
            Reverse => list(args.list()?.iter().rev().cloned().collect()),
            Nth => {
                let items = args.list()?;
                let index = args.number()?;
                Ok(usize::try_from(index - 1).ok().and_then(|i| items.get(i).cloned()).unwrap_or(Value::Nothing))
            }
            SliceFrom => {
                let items = args.list()?;
                let index = args.number()?.max(1) as usize - 1;
                list(items.iter().skip(index).cloned().collect())
            }
            Contains => {
                let (items, wanted) = (args.list()?, args.next()?);
                for item in items.iter() {
                    if self.equal(item, &wanted)? {
                        return truth(true);
                    }
                }
                truth(false)
            }

            Indefinite => Ok(Value::Text(english::indefinite(&args.text(self)?).into())),
            EnglishList => {
                let items = args.list()?;
                let mut texts = Vec::new();
                for item in items.iter() {
                    texts.push(self.render(item)?);
                }
                let and = if args.values.len() > 0 { args.text(self)? } else { "and".into() };
                Ok(Value::Text(english::list(&texts, &and).into()))
            }
            // The guard's, but the guards'
            Possessive => {
                let name = args.text(self)?;
                let several = args.next()?;
                let ending = if self.truth(&several) && name.ends_with('s') { "'" } else { "'s" };
                Ok(Value::Text((name + ending).into()))
            }
            SingularVerb => Ok(Value::Text(english::singular_verb(&args.text(self)?).into())),
            PluralVerb => Ok(Value::Text(english::plural_verb(&args.text(self)?).into())),
            Mention => {
                if let Value::Object(id) = args.next()? {
                    self.mention(id);
                }
                Ok(Value::Nothing)
            }
            // The latest first
            Mentioned => list(self.world.mentioned.iter().rev().map(|id| Value::Object(*id)).collect()),
            // Whether this is only being asked, so that nothing may change
            OnlyAsking => truth(self.matching > 0),

            DeclareVariable => {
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
            // A variable, if nothing else has the name once the whole file
            // has been gone through, and the line does set it
            DeclareIfSet => {
                let name = plain_name(&args.text(self)?);
                if !self.world.names.contains_key(&name) {
                    self.perhaps.push(name);
                }
                Ok(Value::Nothing)
            }
            DeclareProperty => {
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
            DeclareObject => {
                let written = args.text(self)?;
                self.named_object(&written)
            }
            Instantiate => {
                let class = args.object()?;
                let name = self.world.objects[class as usize].name.clone();
                self.before_change()?;
                let id = self.create(&name, false);
                self.world.object_mut(id).parent = Some(class);
                self.created(id)?;
                Ok(Value::Object(id))
            }
            SetClass => {
                let (object, class) = (args.object()?, args.object()?);
                if self.world.is_a(class, object) {
                    return fault("a class can't be a subclass of itself");
                }
                self.before_change()?;
                self.world.object_mut(object).parent = Some(class);
                self.changed(Read::Class(object))?;
                Ok(Value::Object(object))
            }
            IsInstance => match (args.next()?, args.next()?) {
                (Value::Object(object), Value::Object(class)) => {
                    self.looked_up(object, None);
                    truth(self.world.is_a(object, class))
                }
                _ => truth(false),
            },
            Instances => {
                let class = args.object()?;
                self.looked_at(Read::Things);
                let all = 0..self.world.objects.len() as u32;
                list(all.filter(|id| *id != class && self.world.is_a(*id, class)).map(Value::Object).collect())
            }
            VariableAddress => match args.next()? {
                Value::Variable(id) => Ok(Value::Place(Place::Variable(id))),
                // One made by `let`
                place @ Value::Place(Place::Cell(_)) => Ok(place),
                _ => fault("that isn't a variable"),
            },
            PropertyAddress => match args.next()? {
                Value::Object(object) => {
                    let key = match args.next()? {
                        Value::Property(id) => id,
                        Value::Object(id) => OBJECT_KEYS + id,
                        _ => return fault("that isn't a property"),
                    };
                    Ok(Value::Place(Place::Property(object, key)))
                }
                Value::Nothing => match args.next()? {
                    Value::Property(id) if self.world.side(id).is_some() => Ok(Value::Place(Place::Property(NOBODY, id))),
                    _ => fault("nothing has no properties"),
                },
                _ => fault("only things have properties"),
            },
            Peek => {
                let place = args.place()?;
                self.get(place)
            }
            Poke => {
                let (place, value) = (args.place()?, args.next()?);
                self.set(place, value)?;
                // Nothing, since a packet would be taken for more to run
                Ok(Value::Nothing)
            }
            DeclareInverse => {
                let (Value::Property(list), Value::Property(one)) = (args.next()?, args.next()?) else {
                    return fault("only one property can be the inverse of another");
                };
                self.declare_inverse(list, one)?;
                Ok(Value::Nothing)
            }
            DeclareOwner => {
                let property = args.next()?;
                let (Value::Property(property), Value::Object(class)) = (property, args.next()?) else {
                    return fault("a property can only belong to a class, and what comes after \"of\" here isn't one. If something else in the story has the same name as the class's plural, use its singular");
                };
                let owners = Rc::make_mut(&mut self.world.owners).entry(property).or_default();
                if !owners.contains(&class) {
                    owners.push(class);
                }
                Ok(Value::Nothing)
            }
            // The usual one, if it isn't told another
            DeclarePlural => {
                let class = args.object()?;
                match args.values.next() {
                    Some(plural) => {
                        let plural = plain_name(&self.render(&plural)?);
                        Rc::make_mut(&mut self.world.plurals).insert(plural, class);
                    }
                    None => {
                        let plural = plain_name(&crate::english::plural(&self.world.objects[class as usize].name));
                        Rc::make_mut(&mut self.world.plurals).entry(plural).or_insert(class);
                    }
                }
                Ok(Value::Object(class))
            }
            It => Ok(self.world.it.clone().unwrap_or(Value::Nothing)),
            SetIt => {
                let object = args.object()?;
                self.world.it = Some(Value::Object(object));
                Ok(Value::Object(object))
            }
            Name => {
                let object = args.object()?;
                self.looked_at(Read::Name(object));
                Ok(Value::Text(self.world.objects[object as usize].name.as_str().into()))
            }
            Proper => {
                let object = args.object()?;
                truth(self.world.objects[object as usize].proper)
            }
            Rename => {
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
            Alias => {
                let object = args.object()?;
                let alias = args.text(self)?;
                self.world.object_mut(object).aliases.push(alias);
                Ok(Value::Nothing)
            }
            Random => {
                let (low, high) = (args.number()?, args.number()?);
                if high < low {
                    return fault(format!("there are no numbers from {low} to {high}"));
                }
                Ok(Value::Number(self.random(low, high)))
            }

            // A `match in` whose pattern is a text, so its holes are in
            // square brackets
            Match => {
                let group = args.text(self)?;
                let pattern = args.text(self)?;
                let body = args.next()?;
                let elems = parse_pattern(&chars(&pattern), true, &self.world.levels).or_else(fault)?;
                let def = Def {
                    file: format!("in {group}").into(),
                    group: group.to_lowercase().into(),
                    level: STATEMENT,
                    head: pattern.to_lowercase(),
                    params: params(&elems),
                    elems,
                    body: Body::Packet(body),
                    ..Def::default()
                };
                // One made again in play takes the place of the first
                let known = self.known_def(&def).is_some();
                self.add_def(def, known).or_else(fault)?;
                Ok(Value::Nothing)
            }
            Use => {
                let file = args.text(self)?;
                self.use_file(file.trim()).map(|_| Value::Nothing).or_else(fault)
            }
            Tokenize => {
                let text = args.text(self)?;
                Ok(Value::Stream(Rc::new(self.read_source(&text))))
            }
            Execute => match args.next()? {
                Value::Stream(stream) => self.execute(stream),
                _ => fault("only a stream can be executed; tokenize text first"),
            },
            Retry => {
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

            SplitCommand => {
                let line = args.code()?;
                self.split_command(&line)
            }

            DeclareVerb => {
                let written = args.text(self)?;
                let named = self.named_object(&written)?;
                if let Value::Object(id) = named {
                    Rc::make_mut(&mut self.world.verbs).insert(plain_name(&written), id);
                }
                Ok(named)
            }
            WithIt => {
                let (it, packet) = (args.next()?, args.next()?);
                self.run_about(it, packet, mode)
            }
            // Give `it` a name, for whatever is `using` this
            BindName => {
                let name = plain_name(&args.text(self)?);
                let it = self.world.it.clone().unwrap_or(Value::Nothing);
                self.named.insert(name.into(), it);
                truth(true)
            }
            Find => {
                let (items, test) = (args.list()?, args.next()?);
                for item in items.iter() {
                    let result = self.run_about(item.clone(), test.clone(), Mode::Ask)?;
                    if self.truth(&result) {
                        return Ok(item.clone());
                    }
                }
                Ok(Value::Nothing)
            }
            // Each way a condition could be true, as a list of what a
            // variable would be and what @trigger-tag says, or nothing for
            // either
            FindTriggers => {
                let condition = args.code()?;
                let Place::Variable(variable) = args.place()? else { return fault("@find-triggers only knows about variables") };
                let term = self.requirements(&condition);
                let or_nothing = |v: Option<Value>| v.unwrap_or(Value::Nothing);
                let moments = logic::moments(&term, variable).into_iter();
                list(moments.map(|(value, mark)| Value::list(vec![or_nothing(value), or_nothing(mark)])).collect())
            }
            // The same variable in what a condition says has been done
            FindPastTriggers => {
                let condition = args.code()?;
                let Place::Variable(variable) = args.place()? else { return fault("@find-past-triggers only knows about variables") };
                let term = self.requirements(&condition);
                let mut found = Vec::new();
                logic::pasts(&term, variable, &mut found);
                list(found)
            }
            // Always true: a sign for @find-triggers to find
            TriggerTag => truth(true),

            Turn => Ok(Value::Number(self.world.turn)),
            // Something was tried, or done: the first is whether it worked
            RecordAction => {
                let worked = args.next()?;
                let what: Vec<Value> = args.list()?.iter().cloned().collect();
                let turn = self.world.turn;
                self.before_change()?;
                let deeds = Rc::make_mut(&mut self.world.deeds);
                let mut deed = match deeds.iter().rposition(|d| d.what == what) {
                    Some(at) => deeds.remove(at),
                    None => crate::world::Deed { what,tried: turn, done: None },
                };
                deed.tried = turn;
                if matches!(worked, Value::Bool(true)) {
                    deed.done = Some(turn);
                }
                deeds.push(deed);
                self.changed(Read::Past)?;
                Ok(Value::Nothing)
            }
            SearchHistory => {
                let which = args.text(self)?;
                let (since, places, test) = (args.number()?, args.list()?, args.next()?);
                truth(self.recall(which == "tried", since, &places, &test)?)
            }
            // Whether a condition is true, and what is being done now is
            // one of the things that it says has been done
            JustHappened => {
                let test = args.code()?;
                // Where only one thing has to have been done, it can only
                // be this one, so there is no need to go through the rest
                let one = logic::most_recalled(&self.requirements(&test)) <= 1;
                let outer = std::mem::replace(&mut self.struck, false);
                let outer_only = std::mem::replace(&mut self.only_current, one);
                let result = self.run_code(&test, None, Mode::Ask);
                self.only_current = outer_only;
                let struck = std::mem::replace(&mut self.struck, outer);
                truth(self.truth(&result?) && struck)
            }
            WasTrueSince => {
                let Value::Object(object) = args.next()? else { return fault("only things are remembered, so nothing else can be asked what it was") };
                let (index, since) = (args.number()?, args.number()?);
                truth(self.was_so(index as usize, object, since)?)
            }
            PastOf => {
                let (action, word) = (args.object()?, args.text(self)?);
                Rc::make_mut(&mut self.world.verbs).insert(format!("has {}", plain_name(&word)), action);
                Ok(Value::Nothing)
            }
            RunRules => {
                let rules = args.list()?;
                let general_first = args.next()?;
                let general_first = self.truth(&general_first);
                truth(self.follow(&rules, general_first)?)
            }
            Watch | WatchEach => {
                let (test, body) = (args.next()?, args.next()?);
                self.watch(test, body, call == WatchEach)?;
                Ok(Value::Nothing)
            }
            BeginWatching => {
                self.world.watching = true;
                Ok(Value::Nothing)
            }

            PrintLine | Print => {
                let value = args.next()?;
                let mut out = String::new();
                self.render_into(&value, &mut out, true)?;
                self.out.push_str(&out);
                if call == PrintLine {
                    self.out.push('\n');
                }
                Ok(Value::Nothing)
            }
            // For after something that may have said nothing
            EndLine => {
                if !self.out.is_empty() && !self.out.ends_with('\n') {
                    self.out.push('\n');
                }
                Ok(Value::Nothing)
            }
            FixRandomSeed => {
                self.world.fixed_dice = true;
                Ok(Value::Nothing)
            }
            BeginTurn => {
                self.turned = true;
                self.world.turn += 1;
                self.sweep();
                Ok(Value::Nothing)
            }
            Undo => Err(Signal::Host(Request::Undo)),
            Restart => Err(Signal::Host(Request::Restart)),
            Quit => Err(Signal::Host(Request::Quit)),
            Save => Err(Signal::Host(Request::Save)),
            Restore => Err(Signal::Host(Request::Restore)),
            // The one thing that waits. What has been said is handed over
            // first, since it is likely to be the question
            Input => {
                let Some(reader) = &mut self.reader else {
                    return fault("there is nobody to type a line; @input only works while a story is being played");
                };
                match reader(&std::mem::take(&mut self.out)) {
                    Some(line) => Ok(Value::Text(line.trim().into())),
                    None => Err(Signal::Host(Request::Quit)),
                }
            }
        }
    }

    /// The thing with a name, new if the name is.
    fn named_object(&mut self, written: &str) -> Outcome {
        let name = plain_name(written);
        match self.world.names.get(&name) {
            Some(Entity::Object(id)) => Ok(Value::Object(*id)),
            // `count is a random number...` tells a variable something, and
            // declares nothing
            Some(Entity::Variable(_)) => Ok(Value::Nothing),
            Some(_) => fault(format!("\"{name}\" is already a property, so it can't be a thing too")),
            None => {
                let words: Vec<&str> = written.split_whitespace().collect();
                let has_article = name.split(' ').count() < words.len();
                let shown = words[has_article as usize..].join(" ");
                let id = self.create(&shown, !has_article);
                // Some milk is not a milk
                if let (true, "some", Some(Entity::Property(article))) = (has_article, words[0].to_lowercase().as_str(), self.world.names.get("article").copied()) {
                    self.world.object_mut(id).props.insert(article, Value::Text("some".into()));
                }
                Rc::make_mut(&mut self.world.names).insert(name, Entity::Object(id));
                Ok(Value::Object(id))
            }
        }
    }

    pub(crate) fn set(&mut self, place: crate::world::Place, value: Value) -> Result<(), Signal> {
        use crate::world::Place;
        match place {
            Place::Cell(id) => {
                let Some(kept) = Rc::make_mut(&mut self.world.cells).get_mut(&id) else {
                    return fault("this was made by let in a block that has ended");
                };
                *kept = value;
                Ok(())
            }
            Place::Variable(id) => {
                self.before_change()?;
                self.world.variables[id as usize] = value;
                self.changed(Read::Variable(id))
            }
            Place::Property(object, key) => {
                // Saying that something isn't so is true of anything
                if object != NOBODY && !matches!(value, Value::Nothing | Value::Bool(false)) {
                    if let Some(why) = self.world.misfit(object, key) {
                        match &mut self.unfit {
                            Some(unfit) => unfit.push((String::new(), 0, object, key)),
                            None => return fault(why),
                        }
                    }
                }
                if let Some(side) = self.world.side(key) {
                    return self.set_inverse(object, key, side, value);
                }
                self.before_change()?;
                self.world.object_mut(object).props.insert(key, value);
                self.changed(Read::Property(object, key))
            }
        }
    }

    /// Make one property the list of what holds each thing in another.
    fn declare_inverse(&mut self, list: u32, one: u32) -> Result<(), Signal> {
        if self.world.inverses.contains(&(one, list)) {
            return Ok(());
        }
        let name = |id: u32| self.world.properties[id as usize].clone();
        for id in [list, one] {
            if self.world.side(id).is_some() {
                return fault(format!("{} already has an inverse", name(id)));
            }
        }
        if list == one {
            return fault(format!("{} can't be its own inverse", name(list)));
        }
        if self.world.objects.iter().any(|o| o.props.contains_key(&one) || o.props.contains_key(&list)) {
            return fault(format!("say that {} is the inverse of {} before giving either to anything", name(list), name(one)));
        }
        Rc::make_mut(&mut self.world.inverses).push((one, list));
        Ok(())
    }

    /// Set a property that has an inverse, and bring that up to date.
    fn set_inverse(&mut self, object: u32, key: u32, side: Side, value: Value) -> Result<(), Signal> {
        let name = |id: u32| self.world.properties[id as usize].clone();
        let list = match side {
            Side::One { list } => list,
            Side::List { one } => {
                return fault(format!("{0} is the inverse of {1}, so it can't be changed itself; change the {1} of what should be in it", name(key), name(one)));
            }
        };
        if object == NOBODY {
            return fault("nothing has no properties");
        }
        let to = match value {
            Value::Nothing => None,
            Value::Object(id) => Some(id),
            _ => return fault(format!("{} has an inverse, so it can only be a thing or nothing", name(key))),
        };
        let thing = Value::Object(object);
        let from = match self.world.property(object, key) {
            Some(Value::Object(id)) => Some(id),
            _ => None,
        };
        if from == to {
            return Ok(());
        }
        self.before_change()?;
        let playing = self.world.watching;
        if let Some(from) = from {
            if let Some(Value::List(items)) = self.world.object_mut(from).props.get_mut(&list) {
                let items = Rc::make_mut(items);
                if let Some(at) = items.iter().position(|item| *item == thing) {
                    items.remove(at);
                }
            }
        }
        match to {
            None => self.world.object_mut(object).props.remove(&key),
            Some(to) => self.world.object_mut(object).props.insert(key, Value::Object(to)),
        };
        if let Some(to) = to {
            let held = self.world.object_mut(to).props.entry(list).or_insert_with(|| Value::List(Default::default()));
            if let Value::List(items) = held {
                let items = Rc::make_mut(items);
                if playing {
                    // The latest first
                    items.push_front(thing);
                } else {
                    // Until play begins, in the order they were written
                    let at = items.partition_point(|item| matches!(item, Value::Object(id) if *id < object));
                    items.insert(at, thing);
                }
            }
        }
        self.changed(Read::Property(object, key))?;
        for holder in [from, to].into_iter().flatten() {
            self.changed(Read::Property(holder, list))?;
        }
        Ok(())
    }

    fn create(&mut self, name: &str, proper: bool) -> u32 {
        self.world.objects.push(Rc::new(crate::world::Object { name: name.into(), proper, ..Default::default() }));
        self.world.objects.len() as u32 - 1
    }
}

/// The arguments of a host call, taken in order.
pub(crate) struct Args {
    call: HostCall,
    values: std::vec::IntoIter<Value>,
}

impl Args {
    pub fn of(call: HostCall, values: Vec<Value>) -> Args {
        Args { call, values: values.into_iter() }
    }

    fn next(&mut self) -> Outcome {
        self.values.next().ok_or_else(|| Signal::Fault(format!("@{} needs more than that", self.call.name())))
    }

    fn wrong<T>(&self, wanted: &str, got: &Value) -> Result<T, Signal> {
        let got = match got {
            Value::Nothing => "nothing",
            Value::Bool(_) => "a bool",
            Value::Number(_) => "a number",
            Value::Text(_) | Value::Quote { .. } => "text",
            Value::Code(_) => "a closure",
            Value::Object(_) => "a thing",
            Value::Property(_) => "a property",
            Value::Variable(_) | Value::Place(_) | Value::Cell(_) => "a pointer",
            Value::List(_) => "a list",
            Value::Stream(_) => "a stream",
        };
        fault(format!("@{} needs {wanted} and was given {got}", self.call.name()))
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
            other => self.wrong("a closure", &other),
        }
    }

    pub fn list(&mut self) -> Result<Rc<Items>, Signal> {
        match self.next()? {
            Value::List(items) => Ok(items),
            Value::Nothing => Ok(Rc::default()),
            other => self.wrong("a list", &other),
        }
    }

    fn place(&mut self) -> Result<crate::world::Place, Signal> {
        match self.next()? {
            Value::Place(place) => Ok(place),
            other => self.wrong("a pointer", &other),
        }
    }

    fn text(&mut self, vm: &mut Vm) -> Result<String, Signal> {
        let value = self.next()?;
        vm.render(&value)
    }
}
