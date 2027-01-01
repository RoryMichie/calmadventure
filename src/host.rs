//! The host calls, `@name(...)`: everything the library is made from. Each
//! is one instruction of bytecode.

use crate::code::Code;
use crate::english;
use crate::logic;
use crate::matcher::plain_name;
use crate::pattern::{parse_level, parse_pattern, rounded};
use crate::source::{How, New};
use crate::vm::{fault, Effect, Mode, Outcome, Request, Signal, Vm, RELATING};
use crate::watch::Read;
use crate::world::*;
use serde::{Deserialize, Serialize};
use std::rc::Rc;

macro_rules! host_calls {
    ($($call:ident $name:literal,)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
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

// A story file knows these by name, so they can be added to and put in any
// order. One that is removed or renamed stops the stories that use it from
// being read, and one that changes what it does or is given should have a
// new name. `@closure(x)` is read by the matcher.
host_calls! {
    // Values
    Nothing "nothing", True "true", False "false", ParseNumber "parse-number", Template "template",
    CharFromCode "char-from-code", Render "render", ConcatText "concat-text", List "list", CurrentTokens "current-tokens",
    // Arithmetic and comparison
    Add "add", Subtract "subtract", Multiply "multiply", Divide "divide", Remainder "remainder", Less "less", Equal "equal",
    Not "not", Type "type",
    // Running
    If "if", While "while", Run "run", CatchStop "catch-stop", Stop "stop", Panic "panic", And "and", Or "or", Fact "fact",
    Deed "deed", Assert "assert",
    // Memory
    AddressOf "address-of", VariableAddress "variable-address", PropertyAddress "property-address", Peek "peek", Poke "poke",
    // Lists
    Append "append", Prepend "prepend", PopFirst "pop-first", Remove "remove", Flatten "flatten", Map "map",
    Filter "filter", Reduce "reduce", ConcatLists "concat-lists", Count "count", Nth "nth", Contains "contains", SliceFrom "slice-from",
    Range "range", Without "without", Shuffle "shuffle", Sort "sort", Reverse "reverse",
    // English
    Indefinite "indefinite", EnglishList "english-list", Possessive "possessive",
    SingularVerb "singular-verb", PluralVerb "plural-verb", Mention "mention", Mentioned "mentioned", LastNumber "last-number", MakePlural "make-plural", ReadOnly "read-only",
    // The world
    DeclareVariable "declare-variable", DeclareProperty "declare-property", DeclareObject "declare-object",
    DeclareIfSet "declare-if-set", DeclareVerb "declare-verb", DeclareRelation "declare-relation", Instantiate "instantiate", SetClass "set-class",
    IsInstance "is-instance", Instances "instances", It "it", SetIt "set-it", Name "name",
    Proper "proper", Rename "rename", Alias "alias", Random "random",
    // Patterns and streams
    Define "define", Use "use", Tokenize "tokenize", Execute "execute", Retry "retry", SplitCommand "split-command",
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
    Split "split", Replace "replace", Trim "trim", NumberOrNothing "number-or-nothing",
    // Classes
    DeclareOwner "declare-owner", DeclarePlural "declare-plural", DeclareNoun "declare-noun",
    // Links
    LinkAddress "link-address", LinkValues "link-values", Path "path",
    // Names in source
    DeclareAlias "declare-alias",
    // Where to look for what passes a test
    BeginFrom "begin-from", Beginning "beginning",
    // What the player named
    CommandObjects "command-objects",
    // Asking about text
    StartsWith "starts-with", EndsWith "ends-with", IsEmpty "is-empty",
    // What a description is a test of, which leaves `it` alone
    Item "item", WithItem "with-item", FilterItems "filter-items", FindItem "find-item",
    // Leaving a routine early
    CatchReturn "catch-return", Return "return",
    // The player's own words, and source read during play
    TypedLine "typed-line", ExecuteSource "execute-source",
    // Sound, which the host plays
    PlaySound "play-sound", StopSounds "stop-sounds", PlayMusic "play-music",
    // For an editor
    AutocompleteOffer "autocomplete-offer",
}

use HostCall::*;

impl HostCall {
    pub fn of(name: &str) -> Option<HostCall> {
        HostCall::ALL.iter().copied().find(|call| call.name() == name)
    }

    /// Whether it says when its arguments run, and how. These are how
    /// telling something reaches what it is made of.
    pub fn is_form(self) -> bool {
        matches!(self, If | While | And | Or | Fact | Deed | Not | Run | Assert | CatchStop | AddressOf | BeginFrom | CatchReturn)
    }

    /// Whether it would change a snapshot, so can't happen while matching.
    pub fn writes(self) -> bool {
        matches!(
            self,
            DeclareVariable | DeclareIfSet | DeclareProperty | DeclareObject | DeclareVerb | DeclareRelation | Instantiate | SetClass | Poke | Append
                | Prepend | PopFirst | Remove | SetIt | Rename | Alias | Random | Shuffle | Define | Use | Watch | WatchEach
                | BeginWatching | RecordAction | PastOf | FixRandomSeed | Undo | Restart | Quit | Save | Restore | Input | DeclareOwner
                | DeclarePlural | DeclareNoun | DeclareAlias | ExecuteSource | PlaySound | StopSounds | PlayMusic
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
                | StartsWith | EndsWith | IsEmpty | Split | Replace | Trim | NumberOrNothing
        )
    }

    /// Whether it only does something, so there is nothing to ask.
    pub fn only_does(self) -> bool {
        matches!(
            self,
            PrintLine | Print | EndLine | DeclareOwner | Alias | Rename | RecordAction | Define | Watch | WatchEach | PlaySound | StopSounds | PlayMusic
                | AutocompleteOffer
        )
    }

    /// Whether it can be run in this way.
    pub fn can(self, mode: Mode) -> bool {
        match mode {
            Mode::Evaluate => true,
            // These only answer, so there is nothing to tell them
            Mode::Assert => !matches!(
                self,
                Less | Equal | Contains | IsInstance | Or | SearchHistory | WasTrueSince | JustHappened | Find | FindItem | Beginning | StartsWith | EndsWith
                    | IsEmpty
            ),
            Mode::Retract => matches!(self, WithIt | WithItem | Peek | Map | BeginFrom),
        }
    }
}

/// Which of a host call's arguments are code. One that is just the name of
/// a hole is handed over as what the hole holds, and not run.
pub fn takes_code(call: HostCall, index: usize, count: usize) -> bool {
    match call {
        Map | Filter | Reduce => index + 1 == count,
        Poke | WithIt | WithItem | Find | FindItem | FilterItems | AutocompleteOffer => index == 1,
        Define => index == 2 || index == 5,
        Type | FindTriggers | FindPastTriggers | JustHappened | SplitCommand | CommandObjects | Beginning => index == 0,
        Watch | WatchEach => true,
        SearchHistory | Path => index == 3,
        _ => false,
    }
}

const MAX_RANGE: i64 = 1_000_000;

fn truth(truth: bool) -> Outcome {
    Ok(Value::Bool(truth))
}

/// What a property, or a thing used as one, is kept under.
fn key(value: &Value) -> Option<u32> {
    match value {
        Value::Property(id) => Some(*id),
        Value::Object(id) => Some(OBJECT_KEYS + id),
        _ => None,
    }
}

fn list(items: Vec<Value>) -> Outcome {
    Ok(Value::list(items))
}

impl Vm {
    /// The objects the player named in a command, in order. One could be
    /// in a pattern of the story's own, which is in the command's hole.
    fn command_objects(&self, line: &Code) -> Vec<Value> {
        fn look(node: &Node, found: &mut Vec<Value>) {
            match node {
                Node::Object(id) => found.push(Value::Object(*id)),
                Node::Line(_, inner) | Node::Once(inner) => look(inner, found),
                Node::List(nodes) => nodes.iter().for_each(|n| look(n, found)),
                Node::Call { args, .. } => args.iter().for_each(|(_, Arg::Run(n) | Arg::Unrun(n))| look(n, found)),
                _ => {}
            }
        }
        let mut found = Vec::new();
        look(&line.read(Some(&self.world)), &mut found);
        found
    }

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
            // Joining the pieces with the separator always gives the text
            // back, so with an empty one they are the characters
            Split => {
                let (text, separator) = (args.text(self)?, args.text(self)?);
                if separator.is_empty() {
                    return list(text.chars().map(|c| Value::Text(c.to_string().into())).collect());
                }
                list(text.split(&*separator).map(|piece| Value::Text(piece.into())).collect())
            }
            // The empty text is everywhere, so it is never replaced
            Replace => {
                let (text, old, new) = (args.text(self)?, args.text(self)?, args.text(self)?);
                Ok(Value::Text(if old.is_empty() { text } else { text.replace(&*old, &new) }.into()))
            }
            Trim => Ok(Value::Text(args.text(self)?.trim().into())),
            NumberOrNothing => Ok(args.text(self)?.trim().parse().map_or(Value::Nothing, Value::Number)),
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
            Return => {
                let (value, exit) = (args.next()?, args.next()?);
                match exit {
                    Value::Place(exit) if self.exits.contains(&exit) => Err(Signal::Return(exit, value)),
                    _ => fault("what this would return from is over already"),
                }
            }
            If | While | And | Or | Fact | Deed | Not | Run | Assert | CatchStop | AddressOf | BeginFrom | CatchReturn => fault(format!("@{} has to be run as a form", call.name())),

            Map | Filter => {
                let items = args.list()?;
                // With no name for the item, it is `it`
                let hole: Option<crate::name::Name> = if args.values.len() > 1 { Some(plain_name(&args.text(self)?).into()) } else { None };
                let body = args.next()?;
                let mut out = Vec::new();
                let mode = if call == Map { mode } else { Mode::Evaluate };
                for item in items.iter() {
                    let result = if let Some(hole) = &hole {
                        self.run_with(&body, hole, item.clone(), mode)?
                    } else {
                        self.run_about(item.clone(), body.clone(), mode)?
                    };
                    if call == Map {
                        out.push(result);
                    } else if self.tested(&result)? {
                        out.push(item.clone());
                    }
                }
                list(out)
            }
            Reduce => {
                let items = args.list()?;
                let mut so_far = args.next()?;
                let names: Rc<[crate::name::Name]> = Rc::new([plain_name(&args.text(self)?).into(), plain_name(&args.text(self)?).into()]);
                let body = args.next()?;
                for item in items.iter() {
                    so_far = match &body {
                        Value::Code(code) => self.run_code(code, Some((names.clone(), vec![so_far, item.clone()])), Mode::Evaluate)?,
                        value => value.clone(),
                    };
                }
                Ok(so_far)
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
                let (within, wanted) = (args.next()?, args.next()?);
                match &within {
                    Value::Nothing => truth(false),
                    Value::List(items) => {
                        for item in items.iter() {
                            if self.equal(item, &wanted)? {
                                return truth(true);
                            }
                        }
                        truth(false)
                    }
                    Value::Text(_) | Value::Quote { .. } => {
                        let text = self.render(&within)?;
                        truth(text.contains(&*self.render(&wanted)?))
                    }
                    other => args.wrong("a list or text", other),
                }
            }
            StartsWith => {
                let (text, start) = (args.text(self)?, args.text(self)?);
                truth(text.starts_with(&start))
            }
            EndsWith => {
                let (text, end) = (args.text(self)?, args.text(self)?);
                truth(text.ends_with(&end))
            }
            IsEmpty => match args.next()? {
                Value::Nothing => truth(true),
                Value::List(items) => truth(items.len() == 0),
                text @ (Value::Text(_) | Value::Quote { .. }) => truth(self.render(&text)?.is_empty()),
                other => args.wrong("a list or text", &other),
            },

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
            LastNumber => Ok(self.number.map_or(Value::Nothing, Value::Number)),
            // What is being rendered does it, as it has the word
            MakePlural => {
                self.make_plural = true;
                Ok(Value::Nothing)
            }
            // Whether this is only being asked, so that nothing may change
            ReadOnly => truth(self.matching > 0),

            DeclareVariable => {
                let name = plain_name(&args.text(self)?);
                let value = args.next()?;
                match self.world.names.get(&name) {
                    Some(Entity::Variable(_)) => {}
                    Some(_) => return fault(format!("\"{name}\" is already something else")),
                    None => {
                        self.adding_name(&name);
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
            // Nobody is listening but an editor
            AutocompleteOffer => {
                let name = match args.next()? {
                    Value::Variable(id) => {
                        let is_it = |entity: &Entity| matches!(entity, Entity::Variable(other) if *other == id);
                        self.world.names.iter().find(|(_, entity)| is_it(entity)).map(|(name, _)| name.clone()).unwrap_or_default()
                    }
                    name => self.render(&name)?,
                };
                let about = args.values.next().filter(|about| *about != Value::Nothing);
                if let Some(offers) = &mut self.offers {
                    offers.add(&name, about);
                }
                Ok(Value::Nothing)
            }
            DeclareProperty => {
                let name = plain_name(&args.text(self)?);
                let is_adjective = args.values.next().is_some_and(|value| self.truth(&value));
                let was_known = self.world.names.contains_key(&name);
                let made = match self.world.names.get(&name) {
                    Some(Entity::Property(id)) => Ok(Value::Property(*id)),
                    Some(_) => fault(format!("\"{name}\" is already something else, so it can't be a property too")),
                    None => {
                        self.adding_name(&name);
                        Rc::make_mut(&mut self.world.properties).push(name.clone());
                        let id = self.world.properties.len() as u32 - 1;
                        match &*name {
                            "name" => self.world.name = Some(id),
                            "article" => self.world.article = Some(id),
                            _ => {}
                        }
                        Rc::make_mut(&mut self.world.names).insert(name, Entity::Property(id));
                        Ok(Value::Property(id))
                    }
                };
                if let (true, Ok(Value::Property(id))) = (is_adjective, &made) {
                    if Rc::make_mut(&mut self.world.adjectives).insert(*id) && was_known {
                        self.becoming_adjective(&self.world.properties[*id as usize]);
                    }
                    self.forget_gives();
                }
                made
            }
            DeclareObject => {
                let written = args.text(self)?;
                self.named_object(&written)
            }
            Instantiate => {
                let class = args.object()?;
                let name = self.world.objects[class as usize].name.clone();
                self.before_change()?;
                let id = self.create(&name);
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
                    let Some(key) = key(&args.next()?) else { return fault("that isn't a property") };
                    Ok(Value::Place(Place::Property(object, key)))
                }
                Value::Nothing => match args.next()? {
                    Value::Property(id) if self.world.relation(id).is_some() => Ok(Value::Place(Place::Property(NOBODY, id))),
                    _ => fault("nothing has no properties"),
                },
                _ => fault("only objects have properties"),
            },
            Peek => {
                let place = args.place()?;
                self.get_in(place, mode)
            }
            Poke => {
                let (place, value) = (args.place()?, args.next()?);
                self.set(place, value)?;
                // Nothing, since a packet would be taken for more to run
                Ok(Value::Nothing)
            }
            DeclareRelation => {
                let one = args.next()?;
                let (Some(one), inverse @ (Value::Property(_) | Value::Nothing)) = (key(&one), args.next()?) else {
                    return fault("only a property can be a relation, or the inverse of one");
                };
                let inverse = if let Value::Property(id) = inverse { Some(id) } else { None };
                let mut flags = [false; 3];
                for flag in &mut flags {
                    let value = args.next()?;
                    *flag = self.truth(&value);
                }
                self.declare_relation(one, inverse, [flags[0], flags[1]], flags[2])
            }
            LinkAddress => {
                let (from, by, to) = (args.next()?, args.next()?, args.next()?);
                let Some(by) = key(&by) else { return fault("a link has to be by a relation") };
                match (from, to) {
                    (Value::Object(from), Value::Object(to)) => self.link_place(from, by, to).map(Value::Place),
                    (Value::Object(_) | Value::Nothing, Value::Object(_) | Value::Nothing) => Ok(Value::Place(Place::Link(NOBODY, 0, 0))),
                    _ => fault("only objects have links between them"),
                }
            }
            LinkValues => match args.next()? {
                Value::Object(from) => {
                    self.looked_at(Read::Links(from));
                    let mut out: Vec<Value> = Vec::new();
                    for (_, value) in self.world.links.range((from, 0, 0)..=(from, u32::MAX, u32::MAX)) {
                        if !out.contains(value) {
                            out.push(value.clone());
                        }
                    }
                    list(out)
                }
                Value::Nothing => list(Vec::new()),
                _ => fault("only objects have links between them"),
            },
            Path => {
                let (from, to, by, cost) = (args.next()?, args.next()?, args.list()?, args.next()?);
                let Some(by) = by.iter().map(key).collect::<Option<Vec<u32>>>() else { return fault("a path has to be by a relation, or a list of them") };
                match (from, to) {
                    (Value::Object(from), Value::Object(to)) => self.path(from, to, &by, &cost),
                    (Value::Object(_) | Value::Nothing, Value::Object(_) | Value::Nothing) => Ok(Value::Nothing),
                    _ => fault("a path can only be between objects"),
                }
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
                // What has a plural is a class, which some holes want
                self.adding_name(&self.world.objects[class as usize].name);
                // Sword was declared with no article, but it isn't the name
                // of any one sword, so they aren't to inherit that
                if let Some(article) = self.world.article.filter(|_| !self.world.plurals.values().any(|c| *c == class)) {
                    self.world.object_mut(class).props.remove(&article);
                }
                let noun = plain_name(&self.world.objects[class as usize].name);
                match args.values.next() {
                    Some(plural) => {
                        let plural = plain_name(&self.render(&plural)?);
                        self.adding_name(&plural);
                        Rc::make_mut(&mut self.world.plurals).insert(plural.clone(), class);
                        Rc::make_mut(&mut self.world.nouns).insert(noun, plural);
                    }
                    None => {
                        let plural = plain_name(&english::plural(&self.world.objects[class as usize].name));
                        self.adding_name(&plural);
                        Rc::make_mut(&mut self.world.plurals).entry(plural).or_insert(class);
                        // It can have been given one before it was a class
                        if let Some(plural) = self.world.nouns.get(&noun).cloned() {
                            self.adding_name(&plural);
                            Rc::make_mut(&mut self.world.plurals).insert(plural, class);
                        }
                    }
                }
                Ok(Value::Object(class))
            }
            DeclareNoun => {
                let noun = plain_name(&args.text(self)?);
                let plural = plain_name(&args.text(self)?);
                if let Some(Entity::Object(class)) = self.world.names.get(&noun).copied() {
                    if self.world.plurals.values().any(|c| *c == class) {
                        self.adding_name(&plural);
                        Rc::make_mut(&mut self.world.plurals).insert(plural.clone(), class);
                    }
                }
                Rc::make_mut(&mut self.world.nouns).insert(noun, plural);
                Ok(Value::Nothing)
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
                let Some(article) = self.world.article else { return truth(false) };
                let article = self.get(Place::Property(object, article))?;
                truth(article != Value::Nothing && self.render(&article)?.is_empty())
            }
            Rename => {
                let (object, name) = (args.object()?, args.next()?);
                self.rename(object, &name)?;
                Ok(Value::Nothing)
            }
            // What it is of may be further down, so that is only a name yet
            DeclareAlias => {
                let object = plain_name(&args.text(self)?);
                let written = args.text(self)?;
                // One with something to work out in it is only for play
                if let Some((alias, _)) = written.trim().strip_prefix('"').and_then(|rest| rest.split_once('"')).filter(|(alias, _)| !alias.contains('[')) {
                    let alias = plain_name(alias);
                    self.adding_name(&alias);
                    let objects = Rc::make_mut(&mut self.world.aliases).entry(alias).or_default();
                    if !objects.contains(&object) {
                        objects.push(object);
                    }
                }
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
            Define => {
                let group = args.text(self)?;
                let pattern = args.text(self)?;
                let body = args.next()?;
                if group == RELATING[0] {
                    if let Some(why) = self.insane(&pattern.to_lowercase()) {
                        return fault(why);
                    }
                }
                let mut more = |vm: &mut Vm| if args.values.len() == 0 { Ok(String::new()) } else { args.text(vm) };
                let (level, words) = (more(self)?, more(self)?);
                let test = args.values.next().unwrap_or(Value::Nothing);
                let must_replace = args.values.next().is_some_and(|value| self.truth(&value));
                if !words.is_empty() && !words.starts_with("when ") && !words.starts_with("provided ") {
                    return fault(format!("a test begins with \"when\" or \"provided\", and not as \"{words}\" does"));
                }
                let level = if level.is_empty() { None } else { Some(parse_level(&level, &self.world.levels).or_else(fault)?) };
                let pattern = self.read_source(&pattern);
                let elems = parse_pattern(&pattern, true, &self.world.levels).or_else(fault)?;
                let new = New {
                    file: format!("in {group}").into(),
                    group: group.to_lowercase().into(),
                    level,
                    elems,
                    head: show(&self.world, &rounded(&pattern)),
                    test: if words.is_empty() { None } else { Some((words, Body::Packet(test))) },
                    body: Body::Packet(body),
                    how: if must_replace { How::Replace } else { How::Either },
                    line: 0,
                };
                // The verb of a relation can't become another's
                let known = self.world.groups.get(&new.group).into_iter().flatten().map(|i| &self.world.defs[*i]).find(|def| def.elems == new.elems);
                if let (Some(Body::Packet(old @ Value::Property(_))), Body::Packet(body)) = (known.map(|def| &def.body), &new.body) {
                    if old != body {
                        return fault(format!("\"{}\" already means something else", new.head));
                    }
                }
                self.define(new).or_else(fault)?;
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
            TypedLine => Ok(Value::Text(self.typed.as_str().into())),
            ExecuteSource => {
                let text = args.text(self)?;
                match self.try_source(&text)? {
                    Ok(value) => list(vec![value, Value::Nothing]),
                    Err(mistake) => list(vec![Value::Nothing, Value::Text(mistake.as_str().into())]),
                }
            }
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

            CommandObjects => {
                let line = args.code()?;
                list(self.command_objects(&line))
            }
            SplitCommand => {
                let line = args.code()?;
                self.split_command(&line)
            }

            DeclareVerb => {
                let written = args.text(self)?;
                let named = self.named_object(&written)?;
                if let Value::Object(id) = named {
                    self.adding_verb(&plain_name(&written));
                    Rc::make_mut(&mut self.world.verbs).insert(plain_name(&written), id);
                }
                Ok(named)
            }
            WithIt => {
                let (it, packet) = (args.next()?, args.next()?);
                self.run_about(it, packet, mode)
            }
            WithItem => {
                let (item, packet) = (args.next()?, args.next()?);
                self.run_of(item, packet, mode)
            }
            Item => Ok(self.tested_item()),
            // Give what is being tested a name, for whatever is `using` this
            BindName => {
                let name = plain_name(&args.text(self)?);
                let item = self.tested_item();
                self.named.insert(name.into(), item);
                truth(true)
            }
            Find | FindItem => {
                let (items, test) = (args.list()?, args.next()?);
                for item in items.iter() {
                    let result = if call == Find {
                        self.run_about(item.clone(), test.clone(), Mode::Evaluate)?
                    } else {
                        self.run_of(item.clone(), test.clone(), Mode::Evaluate)?
                    };
                    if self.tested(&result)? {
                        return Ok(item.clone());
                    }
                }
                Ok(Value::Nothing)
            }
            FilterItems => {
                let (items, test) = (args.list()?, args.next()?);
                let mut out = Vec::new();
                for item in items.iter() {
                    let result = self.run_of(item.clone(), test.clone(), Mode::Evaluate)?;
                    if self.tested(&result)? {
                        out.push(item.clone());
                    }
                }
                list(out)
            }
            Beginning => {
                let test = args.code()?;
                self.beginning(&test)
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
                let result = self.run_code(&test, None, Mode::Evaluate);
                self.only_current = outer_only;
                let struck = std::mem::replace(&mut self.struck, outer);
                truth(self.tested(&result?)? && struck)
            }
            WasTrueSince => {
                let Value::Object(object) = args.next()? else { return fault("only objects are remembered, so nothing else can be tested for what it was") };
                let (index, since) = (args.number()?, args.number()?);
                truth(self.was_so(index as usize, object, since)?)
            }
            PastOf => {
                let (action, word) = (args.object()?, args.text(self)?);
                let past = format!("has {}", plain_name(&word));
                self.adding_verb(&past);
                Rc::make_mut(&mut self.world.verbs).insert(past, action);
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
                // Something in a quote can print another
                let outer = (self.number.take(), self.respelled.take());
                let result = self.render_into(&value, &mut out, true);
                (self.number, self.respelled) = outer;
                result?;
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
                // What there is to hear goes with it
                self.sounds.borrow_mut().music = self.world.music.clone();
                match reader(&std::mem::take(&mut self.out)) {
                    Some(line) => Ok(Value::Text(line.trim().into())),
                    None => Err(Signal::Host(Request::Quit)),
                }
            }

            PlaySound => {
                let (name, volume) = (args.next()?, args.next()?);
                let sound = self.sound(&name, &volume)?;
                self.sounds.borrow_mut().effects.push(Effect::Play(sound));
                Ok(Value::Nothing)
            }
            StopSounds => {
                self.sounds.borrow_mut().effects.push(Effect::StopAll);
                Ok(Value::Nothing)
            }
            // Which music there is belongs to the world, so that undo and
            // restore bring back what was playing then
            PlayMusic => {
                let (name, volume) = (args.next()?, args.next()?);
                self.world.music = if name == Value::Nothing { None } else { Some(self.sound(&name, &volume)?) };
                Ok(Value::Nothing)
            }
        }
    }

    fn sound(&mut self, name: &Value, volume: &Value) -> Result<Sound, Signal> {
        let mut file = String::new();
        self.render_into(name, &mut file, true)?;
        match volume {
            Value::Number(volume @ 0..=100) => Ok(Sound { file, volume: *volume }),
            _ => fault("the volume of a sound is a number from 0 to 100"),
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
            Some(_) => fault(format!("\"{name}\" is already a property, so it can't be an object too")),
            None => {
                let words: Vec<&str> = written.split_whitespace().collect();
                let has_article = name.split(' ').count() < words.len();
                let shown = words[has_article as usize..].join(" ");
                let id = self.create(&shown);
                // Bob is not a Bob, and some milk is not a milk
                let own = match (has_article, words.first().map(|word| word.to_lowercase()).as_deref()) {
                    (false, _) => Some(""),
                    (true, Some("some")) => Some("some"),
                    _ => None,
                };
                if let (Some(own), Some(article)) = (own, self.world.article) {
                    self.world.object_mut(id).props.insert(article, Value::Text(own.into()));
                }
                self.adding_name(&name);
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
            Place::Link(from, key, to) => self.set_link(from, key, to, value),
            Place::Property(object, key) if self.world.name == Some(key) => self.rename(object, &value),
            Place::Property(object, key) => {
                // Saying that something isn't so is true of anything
                if object != NOBODY && !matches!(value, Value::Nothing | Value::Bool(false)) {
                    self.fits(object, key)?;
                }
                if self.world.relation(key).is_some() {
                    return self.set_related(object, key, value);
                }
                self.before_change()?;
                self.world.object_mut(object).props.insert(key, value);
                self.changed(Read::Property(object, key))
            }
        }
    }

    /// Give an object another name to be shown and typed. Source still has
    /// the one it was declared with.
    fn rename(&mut self, object: u32, name: &Value) -> Result<(), Signal> {
        let name = self.render(name)?;
        if name.trim().is_empty() {
            return fault("an object's name can't be empty");
        }
        self.before_change()?;
        let renamed = self.world.object_mut(object);
        renamed.name = name;
        renamed.renamed = true;
        self.changed(Read::Name(object))
    }

    fn create(&mut self, name: &str) -> u32 {
        self.world.objects.push(Rc::new(crate::world::Object { name: name.into(), ..Default::default() }));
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
            Value::Object(_) => "an object",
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
            other => self.wrong("an object", &other),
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
