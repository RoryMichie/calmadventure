//! Everything a snapshot holds: values, matched code, patterns, objects.
//! A `World` is plain data. Cloning one is undo, writing one is save, and
//! the one left when a story has compiled is the story file.

pub use crate::code::{ChunkRef, Code};
pub use crate::name::Name;
use crate::host::HostCall;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::rc::Rc;

/// One symbol of a stream. Characters are zero and up; metacharacters are
/// below zero, and index `World::metas`.
pub type Sym = i32;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Meta {
    /// Written `#name` in source.
    Named(String),
    /// A finished value standing in a stream as one symbol.
    Value(Value),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Value {
    Nothing,
    Bool(bool),
    Number(i64),
    Text(Rc<str>),
    /// Text and packets, unravelled only when said. `it` is the object
    /// whose property the quote was read from.
    Quote { parts: Rc<Items>, it: Option<u32> },
    /// A packet: code that has not been run.
    Code(Rc<Code>),
    Object(u32),
    Property(u32),
    Variable(u32),
    Place(Place),
    List(Rc<Items>),
    Stream(Rc<Vec<Sym>>),
    /// What a block keeps for a name made by `let`. This is only ever in a
    /// frame; the value itself is in `World::cells`.
    Cell(u64),
}

/// What is in a list. Either end can be added to or taken from without
/// moving the rest.
pub type Items = VecDeque<Value>;

impl Value {
    pub fn list(items: Vec<Value>) -> Value {
        Value::List(Rc::new(items.into()))
    }

    /// What `@type` calls it.
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Nothing => "nothing",
            Value::Bool(_) => "bool",
            Value::Number(_) => "number",
            Value::Text(_) => "text",
            Value::Quote { .. } => "template",
            Value::Code(_) => "closure",
            Value::Object(_) => "object",
            Value::Property(_) => "property",
            Value::Variable(_) => "variable",
            Value::Place(_) => "pointer",
            Value::List(_) => "list",
            Value::Stream(_) => "stream",
            Value::Cell(_) => "pointer",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Place {
    Variable(u32),
    /// A thing's property. The thing is `NOBODY` for one in a relation,
    /// asked of nothing: nothing is nowhere, and holds nothing.
    Property(u32, u32),
    Cell(u64),
    /// What a link carries: a thing, the first end of a relation, and what
    /// that holds. The thing is `NOBODY` for one that can't be there.
    Link(u32, u32, u32),
}

/// What the holes of a pattern were filled with. Frames never change once
/// made, so packets can share them freely.
pub type Env = Option<Rc<Frame>>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    /// The names, which are usually a definition's, and what each has.
    pub names: Rc<[Name]>,
    pub values: Vec<Value>,
    pub parent: Env,
}

pub fn look_up<'a>(env: &'a Env, name: &Name) -> Option<&'a Value> {
    let mut at = env;
    while let Some(frame) = at {
        if let Some(index) = frame.names.iter().position(|n| n == name) {
            return frame.values.get(index);
        }
        at = &frame.parent;
    }
    None
}

/// Matched code, as it is while a story is being read. See `code` for what
/// becomes of it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Node {
    Literal(Value),
    Call { def: usize, args: Vec<(Name, Arg)> },
    /// `@name(...)`, a request to the VM.
    Host { name: HostCall, args: Vec<Rc<Node>> },
    /// `@closure(x)`: what is in a hole, without running it.
    Packet(Name),
    Local(Name),
    /// Where something made by `let` is kept, for changing it.
    Place(Name),
    Object(u32),
    Variable(u32),
    Block(Vec<Rc<Node>>),
    /// A statement of a block, and the line of its file that it is on.
    Line(u32, Rc<Node>),
    /// A statement of a block whose value the rest know by a name.
    Let(Name, Rc<Node>),
    List(Vec<Rc<Node>>),
    /// Code that can use what `@bind-name` has just named.
    Named(Vec<Name>, Rc<Node>),
    /// Code giving a packet, which can do so when it is run.
    Deferred(Vec<Name>, Rc<Node>),
    /// Readings nothing could choose between, and the span they read.
    Choice { start: usize, end: usize, options: Vec<Rc<Node>> },
    /// A packet of some code, as the body of a `def` in a block is. `inline`
    /// makes these too, and it alone makes the rest.
    Packed(Rc<Node>),
    /// What is in a hole, as when one is all that is put in another.
    Passed(Name),
    /// Code asked for its answer, which is then run if it is a packet.
    Again(Rc<Node>),
    /// The same in what a host call is given, but run only once all it is
    /// given has been worked out.
    Later(Rc<Node>),
    /// Code in a host call that runs what it is given, but not what comes
    /// of this.
    Once(Rc<Node>),
}

impl Node {
    /// Whether what this gives has been run already, so that a host call
    /// that runs what it is given doesn't run it again.
    pub fn is_run_once(&self) -> bool {
        matches!(self, Node::Local(_) | Node::Again(_) | Node::Once(_))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Arg {
    Run(Rc<Node>),
    Unrun(Rc<Node>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Elem {
    /// Lower-cased characters.
    Literal(Vec<Sym>),
    /// `take/get`: any one of these.
    Either(Vec<Vec<Sym>>),
    Meta(Sym),
    Space,
    Hole { name: Name, kind: Kind },
}

/// A pattern's precedence: the smaller, the more tightly it binds. There is
/// room between these for a story's own.
pub type Level = i16;
const STEP: Level = 1000;

/// The names of the levels every story has, the tightest first. They are
/// known here because a `def` that doesn't say is given one.
pub const LEVELS: [&str; 13] = [
    "primary", "postfix", "call", "infix", "multiplicative", "additive", "clause", "comparison", "not", "and", "or", "assignment", "statement",
];

/// Names, numbers, and patterns closed at both ends.
pub const PRIMARY: Level = 0;
/// Routines, as in `count of L`.
pub const CALL_LEVEL: Level = 2 * STEP;
/// Routines that begin with what they are given. One takes any that don't,
/// so `x outweighs weight of y` needs no brackets.
pub const INFIX: Level = 3 * STEP;
pub const CLAUSE: Level = 6 * STEP;
/// The latest that anything asking one question groups, so that `its` and
/// `becoming` stop short of `and`.
pub const COMPARISON: Level = 7 * STEP;
/// Patterns with a phrase at an edge.
pub const STATEMENT: Level = 12 * STEP;

/// The levels a story has added, by name.
pub type Levels = BTreeMap<String, Level>;

pub fn level_named(name: &str, added: &Levels) -> Option<Level> {
    let known = LEVELS.iter().position(|l| *l == name).map(|index| index as Level * STEP);
    known.or_else(|| added.get(name).copied())
}

/// What a hole takes by level, when it says: `phrase up to postfix`, or
/// `phrase after postfix`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Binding {
    Any,
    UpTo(Level),
    After(Level),
}

impl Binding {
    pub fn fits(self, level: Level) -> bool {
        match self {
            Binding::Any => true,
            Binding::UpTo(most) => level <= most,
            Binding::After(least) => level > least,
        }
    }
}

/// What kind of value a hole says it is for. See `gives`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Wants {
    Anything,
    List,
    Object,
    /// A condition about `it`, or about what an earlier hole has named. See
    /// `depends`.
    AboutIt,
    /// Something that is sure not to be a condition, as 3 isn't.
    Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    /// Anything matching a group of patterns, or naming a thing in a scope.
    Group {
        group: Name,
        unrun: bool,
        binding: Binding,
        many: bool,
        knowing: Option<Name>,
        /// Names introduced in it can't be used outside.
        private: bool,
        /// Read as if `it` came first.
        its: bool,
        /// Read with `becomes` as `is`.
        becoming: bool,
        /// Read as if `it is` came first.
        past: bool,
        /// Read as if `its` came first.
        whose: bool,
        /// Read without its `not`: `x is not lit` as `x is lit`.
        denied: bool,
        /// Not handed over, but remembered: see `Memory`.
        kept: bool,
        /// Whatever is picked at random in it is picked once, and before
        /// the rest: see `Vm::picked_first`.
        once: bool,
        /// A body that `return` ends: see `leaving`.
        returning: bool,
        /// Takes a phrase however late it groups, even at an edge.
        question: bool,
        /// Takes several things from a scope, or all: see `Several`.
        each: bool,
        /// What a value has to be, where what the pattern means doesn't say.
        wants: Wants,
    },
    /// What can follow `it is` and ends there, as `heavy` can if there is
    /// an `(x) is heavy`.
    Quality,
    /// Words that `@bind-name` will name something by.
    Naming,
    /// An action as in `taking`, or an event.
    Doing,
    /// An action as in `takes`.
    Does,
    /// An action as in `to take`.
    Do,
    /// An action as in `has taken`.
    Done,
    Word,
    Digits,
    /// Words that need not mean anything yet.
    Fresh,
    /// Words that the rest of a block will know what this statement gives
    /// by. Only a statement in a block can have one.
    Local,
    /// Characters up to whatever the pattern has next, on one line.
    Raw,
    RawExcept(Vec<Sym>),
    /// The rest of the line, comments and all.
    Rest,
    /// The rest of the line, up to a comment.
    Line,
    Block,
    Declarations,
    Variable,
    Property,
    /// Words of routines before the name of a property, which are about what
    /// it is of `it`: `lowercase name`, as in the den's lowercase name.
    Prefixed,
    /// The name of a class, or its plural.
    Class,
    /// A value standing in the stream as one symbol.
    Symbol,
    /// Words up to what the pattern has next, beginning with a verb as it
    /// is after a name: `takes`.
    Verb,
    /// No words at all, but a variable of its own for each place in the
    /// source that uses the pattern.
    Memory,
    /// No words either, but where the routine or rule it is used in ends.
    /// See `leaving`.
    Exit,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Body {
    /// Matched the first time it is wanted, so that it can use patterns
    /// defined after it. `group` is what it is read as: a phrase, a tail
    /// when written in braces, or the condition of a guard. A story file
    /// has only the code that came of it, and not the text.
    Source { text: Rc<Vec<Sym>>, line: usize, group: Name },
    Packet(Value),
    /// A routine written more than once, each time with a `when`. These are
    /// definitions of their own, the newest first.
    Versions(Vec<usize>),
}

impl Default for Body {
    fn default() -> Body {
        Body::Packet(Value::Nothing)
    }
}

/// The names of a pattern's holes, for the frames of its calls.
pub fn params(elems: &[Elem]) -> Rc<[Name]> {
    crate::pattern::holes(elems).copied().collect()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Def {
    pub group: Name,
    pub level: Level,
    pub head: String,
    /// None in a story file, if nothing the player types is matched with
    /// it.
    pub elems: Vec<Elem>,
    /// What its holes are called.
    pub params: Rc<[Name]>,
    /// The definition of what comes after `provided`: a test of what the
    /// holes hold, without which this isn't a reading.
    pub guard: Option<usize>,
    /// Whether it is ordinary code whose holes all take values, with no
    /// guard. Only these can have versions.
    pub routine: bool,
    /// For a version of a routine, the definition of what comes after
    /// `when`, and whether it takes the place of those less close.
    pub when: Option<usize>,
    pub instead: bool,
    pub body: Body,
    pub file: Name,
    pub line: usize,
    /// What the body was matched as, kept only while it is being asked
    /// about.
    #[serde(skip)]
    pub compiled: RefCell<Option<Rc<Node>>>,
    /// The same as bytecode.
    pub code: RefCell<Option<ChunkRef>>,
}

impl Def {
    /// Whether nothing is left of it but its number: see `pack`.
    pub fn is_gone(&self) -> bool {
        self.group.is_empty()
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Object {
    pub name: String,
    /// Given a name since it was made. Until then it was declared with an
    /// article or none, or has its class's name, so a class whose members
    /// have no article doesn't take away its own.
    pub renamed: bool,
    pub aliases: Vec<String>,
    pub parent: Option<u32>,
    pub props: BTreeMap<u32, Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Entity {
    Object(u32),
    Variable(u32),
    Property(u32),
}

/// Something to run as a condition becomes true. With `each`, it is asked
/// of every thing, as `it`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Watch {
    pub test: Value,
    pub body: Value,
    pub each: bool,
}

/// A condition about `it` that something asks the past of, noticed while a
/// story is read so that it can be followed from the start of play. It is
/// asked of one thing, or of every thing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Memory {
    pub test: Value,
    pub only: Option<u32>,
}

/// Something that has been done: what, by whom, and to what. The turns are
/// the last on which it was tried, and on which it worked, if it has.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Deed {
    pub what: Vec<Value>,
    pub tried: i64,
    pub done: Option<i64>,
}

/// A sound file by its name, which the host finds, and how loud it is, from
/// 0 to 100.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sound {
    pub file: String,
    pub volume: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
/// What seldom changes in play is behind an `Rc`, and so is each thing, so
/// that a snapshot shares all that a turn didn't touch. Change those with
/// `Rc::make_mut`, or `object_mut`.
pub struct World {
    pub metas: Rc<Vec<Meta>>,
    pub defs: Rc<Vec<Rc<Def>>>,
    pub groups: Rc<BTreeMap<Name, Vec<usize>>>,
    pub scopes: Rc<BTreeMap<Name, usize>>,
    pub levels: Rc<Levels>,
    pub names: Rc<BTreeMap<String, Entity>>,
    pub objects: Vec<Rc<Object>>,
    pub variables: Vec<Value>,
    /// The values of names made by `let`. One goes when its block ends,
    /// unless there is still something that could ask for it.
    pub cells: Rc<BTreeMap<u64, Value>>,
    pub properties: Rc<Vec<String>>,
    /// The properties that were declared as adjectives, so are only ever
    /// true or false.
    pub adjectives: Rc<BTreeSet<u32>>,
    /// Pairs of properties that are kept in step, as location and contents
    /// are.
    pub relations: Rc<Vec<Relation>>,
    /// What links carry, for those that do, by the numbers of a
    /// `Place::Link`. An undirected one is here both ways round.
    pub links: Rc<BTreeMap<(u32, u32, u32), Value>>,
    /// The classes a property is only for. One that isn't here is for
    /// anything.
    pub owners: Rc<BTreeMap<u32, Vec<u32>>>,
    /// Classes by their plurals. Anything in `names` hides one, so that a
    /// story can still have a variable called cards.
    pub plurals: Rc<BTreeMap<String, u32>>,
    /// The plurals of nouns that were given one, for text. A noun needn't be
    /// the name of anything.
    pub nouns: Rc<BTreeMap<String, String>>,
    /// What objects are also called, and the names of those that are.
    /// Anything in `names` or `plurals` hides one, and one that is of
    /// several objects is of no use in source.
    pub aliases: Rc<BTreeMap<String, Vec<String>>>,
    /// The properties `name` and `article`, once there are any. The first is
    /// kept as the name of an object, and not with its properties.
    pub name: Option<u32>,
    pub article: Option<u32>,
    /// What `it` is: a thing, or an item of the list being gone through.
    pub it: Option<Value>,
    /// The things named in what has been said or done, the latest last.
    pub mentioned: Rc<Vec<u32>>,
    pub random: u64,
    pub seen: Rc<BTreeSet<u64>>,
    /// Which story this is a world of: a hash of all its source.
    pub story: u64,
    /// Whether the dice are to fall the same way each time it is played.
    pub fixed_dice: bool,
    /// What music is playing, over and over.
    pub music: Option<Sound>,
    /// Actions by their -ing form, and events by name. One given a past of
    /// its own is also here as `has shewn`.
    pub verbs: Rc<BTreeMap<String, u32>>,
    /// Counted by `@begin-turn`.
    pub turn: i64,
    /// Everything that has been done, the latest last.
    pub deeds: Rc<Vec<Deed>>,
    pub memories: Rc<Vec<Memory>>,
    /// The last turn on which a memory was true of a thing, for those that
    /// have stopped being so.
    pub remembered: Rc<BTreeMap<(usize, u32), i64>>,
    pub watches: Rc<Vec<Watch>>,
    /// Whether changes count yet. They don't while a story is set up.
    pub watching: bool,
    /// Where what the library's definitions come to is, until the story is
    /// packed.
    #[serde(skip)]
    pub library: Option<Rc<crate::library::Library>>,
}

/// Property numbers from here up are objects used as keys: the exit of a
/// room in a direction is kept under the direction.
pub const OBJECT_KEYS: u32 = 1 << 30;

/// The number of no object.
pub const NOBODY: u32 = u32::MAX;

/// Two properties, each saying from its own end which things are related. If
/// a thing has another in the first, that has it in the second.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Relation {
    /// The same one twice if it is undirected. The first can be a thing
    /// used as a key, as a direction is.
    pub ends: [u32; 2],
    /// Whether each of those holds a list of things, or only one.
    pub many: [bool; 2],
    /// Whether following the first can lead back to where it began.
    pub loops: bool,
}

impl World {
    /// The symbol for `#name`, new if the name is.
    pub fn meta(&mut self, name: &str) -> Sym {
        let name = name.to_lowercase();
        let found = self.metas.iter().position(|m| matches!(m, Meta::Named(n) if *n == name));
        let index = found.unwrap_or_else(|| {
            Rc::make_mut(&mut self.metas).push(Meta::Named(name));
            self.metas.len() - 1
        });
        -(index as Sym) - 1
    }

    /// A symbol standing for a value.
    pub fn symbol(&mut self, value: Value) -> Sym {
        let found = self.metas.iter().position(|m| matches!(m, Meta::Value(v) if *v == value));
        let index = found.unwrap_or_else(|| {
            Rc::make_mut(&mut self.metas).push(Meta::Value(value));
            self.metas.len() - 1
        });
        -(index as Sym) - 1
    }

    pub fn meta_of(&self, sym: Sym) -> Option<&Meta> {
        if sym >= 0 {
            return None;
        }
        self.metas.get((-(sym as i64) - 1) as usize)
    }

    pub fn object_mut(&mut self, id: u32) -> &mut Object {
        Rc::make_mut(&mut self.objects[id as usize])
    }

    pub fn is_a(&self, object: u32, class: u32) -> bool {
        let mut at = Some(object);
        while let Some(id) = at {
            if id == class {
                return true;
            }
            at = self.objects[id as usize].parent;
        }
        false
    }

    /// Why a thing can't be given a property, if it can't.
    pub fn misfit(&self, object: u32, property: u32) -> Option<String> {
        let owners = self.owners.get(&property)?;
        if owners.iter().any(|class| self.is_a(object, *class)) {
            return None;
        }
        let classes: Vec<String> = owners.iter().map(|class| crate::english::plural(&self.objects[*class as usize].name)).collect();
        Some(format!(
            "\"{}\" belongs to {}, and {} isn't one",
            self.properties[property as usize],
            crate::english::list(&classes, "and"),
            self.the(object)
        ))
    }

    /// An object's name for a message: the lamp, or Bob.
    pub fn the(&self, object: u32) -> String {
        let name = &self.objects[object as usize].name;
        let article = self.article.and_then(|article| self.property(object, article));
        if article.is_some_and(|article| is_empty(&article)) { name.clone() } else { format!("the {name}") }
    }

    /// What a name in source stands for.
    pub fn named(&self, name: &str) -> Option<Entity> {
        self.names.get(name).copied().or_else(|| self.plurals.get(name).map(|class| Entity::Object(*class))).or_else(|| {
            let mut objects = self.aliases.get(name)?.iter().filter_map(|of| match self.names.get(of) {
                Some(Entity::Object(id)) => Some(*id),
                _ => self.plurals.get(of).copied(),
            });
            let first = objects.next()?;
            objects.all(|other| other == first).then_some(Entity::Object(first))
        })
    }

    /// What a property is called, or a thing used as one.
    pub fn key_name(&self, key: u32) -> &str {
        match key.checked_sub(OBJECT_KEYS) {
            Some(id) => &self.objects[id as usize].name,
            None => &self.properties[key as usize],
        }
    }

    /// The relation a property is in, if it is in one, and which end it is.
    pub fn relation(&self, property: u32) -> Option<(&Relation, usize)> {
        self.relations.iter().find_map(|relation| relation.ends.iter().position(|end| *end == property).map(|end| (relation, end)))
    }

    /// What a thing is related to, from the end that is this property.
    pub fn related(&self, object: u32, property: u32) -> Vec<u32> {
        let thing = |value: &Value| if let Value::Object(id) = value { Some(*id) } else { None };
        match self.objects.get(object as usize).and_then(|o| o.props.get(&property)) {
            Some(Value::List(items)) => items.iter().filter_map(thing).collect(),
            Some(value) => thing(value).into_iter().collect(),
            None => Vec::new(),
        }
    }

    /// A property of an object or of the nearest class that has it. One in a
    /// relation is each thing's own.
    pub fn property(&self, object: u32, property: u32) -> Option<Value> {
        if let Some((relation, end)) = self.relation(property) {
            let own = self.objects.get(object as usize).and_then(|o| o.props.get(&property)).cloned();
            return own.or_else(|| relation.many[end].then(|| Value::List(Default::default())));
        }
        if self.name == Some(property) {
            return self.objects.get(object as usize).map(|o| Value::Text(o.name.as_str().into()));
        }
        let mut at = Some(object);
        while let Some(id) = at {
            let holder = &self.objects[id as usize];
            if let Some(value) = holder.props.get(&property) {
                // A class can say that names in it have no article, which
                // isn't about "the guard" or a new person
                let not_meant = self.article == Some(property) && id != object && !self.objects[object as usize].renamed && is_empty(value);
                return if not_meant { None } else { Some(value.clone()) };
            }
            at = holder.parent;
        }
        None
    }
}

/// Whether a value is text with nothing in it, without running anything.
fn is_empty(value: &Value) -> bool {
    match value {
        Value::Text(text) => text.is_empty(),
        Value::Quote { parts, .. } => parts.iter().all(is_empty),
        _ => false,
    }
}

/// A stream as text, metacharacters shown by name.
pub fn show(world: &World, stream: &[Sym]) -> String {
    let mut out = String::new();
    for &sym in stream {
        match world.meta_of(sym) {
            None => out.push(char::from_u32(sym as u32).unwrap_or('\u{fffd}')),
            Some(Meta::Named(name)) => {
                out.push('#');
                out.push_str(name);
            }
            Some(Meta::Value(Value::Object(id))) => out.push_str(&world.objects[*id as usize].name),
            Some(Meta::Value(_)) => out.push_str("<value>"),
        }
    }
    out
}

pub fn chars(text: &str) -> Vec<Sym> {
    text.chars().map(|c| c as Sym).collect()
}
