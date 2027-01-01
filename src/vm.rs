//! The VM: takes a stream, matches it against the root patterns, and runs
//! the result. It never hears of saying, typing or taking; those are
//! patterns the standard library makes from the host calls. `run` is how
//! code is run, and `host` is what the host calls do.

use crate::depends::Depends;
use crate::english;
use crate::gives::{Gives, Takes};
use crate::hints::{Hinted, Stuck};
use crate::host::{Args, HostCall};
use crate::logic::Term;
use crate::matcher::*;
use crate::pattern::*;
use crate::trace::{Did, Trace};
use crate::watch::{Read, Watching};
use crate::world::*;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::rc::{Rc, Weak};

/// Why running something stopped early.
#[derive(Debug, Clone, PartialEq)]
pub enum Signal {
    /// `@stop()`, caught by `@catch-stop`.
    Stop,
    /// `@return(value, exit)`, caught by the `@catch-return` with the same
    /// place. There always is one, as it is looked for first.
    Return(Place, Value),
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

/// How `@input` gets a line in the middle of a turn. It is given what has
/// been said and not yet shown, and gives nothing if there is no more to
/// read.
pub type Reader = Box<dyn FnMut(&str) -> Option<String>>;

/// What there is to hear, for the host to play.
#[derive(Debug, Default)]
pub struct Sounds {
    /// What has happened and not yet been taken by the host, in order.
    pub effects: Vec<Effect>,
    /// The world's music, as it was when the host was last shown something.
    pub music: Option<Sound>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    Play(Sound),
    /// Not the music, which isn't one of these.
    StopAll,
}

/// How code is run. A statement is asserted, and an expression is evaluated.
/// Most code does the same either way, but asserting a fact makes it true,
/// and evaluating it tests whether it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mode {
    Evaluate,
    Assert,
    /// Makes a fact false.
    Retract,
}

impl Mode {
    /// What is wrong with something that can't be run this way.
    pub fn wrong(self) -> &'static str {
        match self {
            Mode::Evaluate => "does something, and returns no value",
            Mode::Assert => "can be tested, but not made true",
            Mode::Retract => "can't be made false",
        }
    }
}

pub fn fault<T>(message: impl Into<String>) -> Result<T, Signal> {
    Err(Signal::Fault(message.into()))
}

/// The verbs of relations, and those that deny them.
pub const RELATING: [&str; 2] = ["relating", "unrelating"];

/// Groups that may be empty: those the VM looks in by name, and those above.
const KNOWN_GROUPS: &[&str] = &["phrase", "root", "declaration", "autocomplete", "whitespace", "delimited", "continuing", "tail", "command", "pronoun", "string", RELATING[0], RELATING[1]];

const MOST_MENTIONED: usize = 64;

pub struct Vm {
    pub world: World,
    /// What has been printed and not yet taken by the host.
    pub out: String,
    /// Shared with the host, which is asked for a line with only the text.
    pub sounds: Rc<RefCell<Sounds>>,
    pub reader: Option<Reader>,
    pub errors: Vec<String>,
    /// The statements of each file, with their lines, until it is known
    /// that they only tell what can be told.
    pub(crate) statements: Vec<(String, usize, Rc<Node>)>,
    /// Things given a property that belongs to a class they aren't of, with
    /// the line that did it. Kept only while compiling, since what class a
    /// thing is can be further down.
    pub(crate) unfit: Option<Vec<(String, usize, u32, u32)>>,
    /// Names from the line just read by `@declare-if-set`.
    pub(crate) perhaps: Vec<String>,
    pub dir: PathBuf,
    /// Whether the line just executed took a turn, and so can be undone.
    pub turned: bool,
    pub(crate) matching: usize,
    pub(crate) stream: Rc<Vec<Sym>>,
    /// The last line the player typed. The stream may be another by the
    /// time it is asked for, as when it is a report that it can't be read.
    pub(crate) typed: String,
    /// The last hint, as a routine with a mistake in it is read again for
    /// each thing that uses it.
    pub(crate) hinted: Option<Hinted>,
    misunderstanding: bool,
    /// The guards now being compiled, whose patterns can't be used yet.
    pub(crate) guarding: Vec<usize>,
    /// The scopes being looked in, likewise.
    pub(crate) scoping: Vec<Name>,
    pub(crate) depth: usize,
    /// What `@bind-name` last named, until it is taken up by what knows it.
    pub(crate) named: BTreeMap<Name, Value>,
    /// What a description is being tested of, while that isn't `it`. In
    /// `rooms where there is a lamp in it`, this is each lamp, and `it` is
    /// still the room.
    pub(crate) item: Option<Value>,
    /// The last number in what is being printed, for what comes after it to
    /// agree with.
    pub(crate) number: Option<i64>,
    /// Whether the word before the hole being rendered is to be made plural,
    /// and where the last that was begins.
    pub(crate) make_plural: bool,
    pub(crate) respelled: Option<usize>,
    /// Whether what `@search-history` last found is what is being done now.
    pub(crate) struck: bool,
    /// Whether `@search-history` need only look at what is being done now.
    pub(crate) only_current: bool,
    /// What has been looked at, while a watched condition is asked.
    pub(crate) reads: Option<BTreeSet<Read>>,
    pub(crate) watching: Option<Watching>,
    /// Conditions as `logic` sees them, by where the packet is. Keeping
    /// the packet keeps its place from being used again.
    pub(crate) unfolded: HashMap<usize, (Rc<Code>, Rc<Term>)>,
    /// The patterns of groups, sorted out for matching.
    pub(crate) heads: crate::heads::QuickMap<Name, Rc<crate::heads::Heads>>,
    /// The versions of a routine, the closest first.
    pub(crate) ordered: HashMap<usize, Rc<Vec<usize>>>,
    /// What patterns give, by what their holes do, and what they take. See
    /// `gives`.
    pub(crate) gives: HashMap<(usize, Vec<Gives>), Gives>,
    pub(crate) takes: HashMap<usize, Takes>,
    /// What they depend on, by what their holes do. See `depends`.
    pub(crate) depends: HashMap<(usize, Vec<Depends>), Depends>,
    /// The first in `weighing` that something being weighed comes back to.
    pub(crate) back_to: usize,
    /// What `return` could end at the moment, the innermost last.
    pub(crate) exits: Vec<Place>,
    /// Those that is being worked out for, and those being compiled.
    pub(crate) weighing: Vec<usize>,
    pub(crate) compiling: Vec<usize>,
    /// Whether an answer was cut short, and so isn't to be kept.
    pub(crate) unsure: bool,
    /// The next cell's number. It never goes back, even by undo.
    pub(crate) next_cell: u64,
    /// Cells whose block has ended, but which something could still ask
    /// for, with the frames that are in the way.
    pub(crate) escaped: Vec<(Weak<Frame>, u64)>,
    /// How many of those there can be before they are looked over.
    pub(crate) sweep_at: usize,
    /// How often matching has asked a guard or looked in a scope, whose
    /// answers aren't only in the source.
    pub(crate) consulted: usize,
    /// The bodies that did so when they were matched, or made something, so
    /// that they can't be kept in an image.
    pub(crate) unkept: BTreeSet<usize>,
    /// Whether nothing but what every story begins with has been read.
    pub(crate) fresh: bool,
    /// Read the library's source, and not its image.
    pub without_library: bool,
    /// Read none of the files beside a story.
    pub(crate) only_library: bool,
    /// The files looked for by `use`, with a hash of each that was there,
    /// while an image is made.
    pub(crate) sources: Option<Vec<(PathBuf, Option<u64>)>>,
    /// The images looked for beside the source.
    pub(crate) images: HashMap<PathBuf, Option<&'static [u8]>>,
    /// What an editor has of the files of a story, by where they are, in
    /// place of what is there. See `complete`.
    pub(crate) unsaved: HashMap<String, String>,
    /// The files read, while someone wants them.
    pub(crate) read: Option<Vec<crate::complete::Read>>,
    /// Where `@autocomplete-offer` puts things, while someone wants them.
    pub(crate) offers: Option<crate::complete::Offers>,
    /// Whether nobody will see what is said of mistakes, so that it needn't
    /// be worked out.
    pub(crate) quiet: bool,
    /// Where all that is run is written down, while someone wants it.
    pub(crate) trace: Option<Box<Trace>>,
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
            sounds: Default::default(),
            reader: None,
            errors: Vec::new(),
            statements: Vec::new(),
            unfit: None,
            perhaps: Vec::new(),
            dir: PathBuf::new(),
            turned: false,
            matching: 0,
            stream: Rc::new(Vec::new()),
            typed: String::new(),
            hinted: None,
            misunderstanding: false,
            guarding: Vec::new(),
            scoping: Vec::new(),
            depth: 0,
            named: BTreeMap::new(),
            item: None,
            number: None,
            make_plural: false,
            respelled: None,
            struck: false,
            only_current: false,
            reads: None,
            watching: None,
            unfolded: HashMap::new(),
            heads: Default::default(),
            ordered: HashMap::new(),
            gives: HashMap::new(),
            takes: HashMap::new(),
            depends: HashMap::new(),
            back_to: usize::MAX,
            exits: Vec::new(),
            weighing: Vec::new(),
            compiling: Vec::new(),
            unsure: false,
            next_cell: 0,
            escaped: Vec::new(),
            sweep_at: 0,
            consulted: 0,
            unkept: BTreeSet::new(),
            fresh: false,
            without_library: false,
            only_library: false,
            sources: None,
            images: HashMap::new(),
            unsaved: HashMap::new(),
            read: None,
            offers: None,
            quiet: false,
            trace: None,
        }
    }

    /// Go to another state of the same story, giving the one left.
    pub fn replace_world(&mut self, world: World) -> World {
        self.watching = None;
        // Those were cells of the other world
        self.escaped.clear();
        self.heads.clear();
        // It may not have all of the same definitions
        self.ordered.clear();
        self.unfolded.clear();
        self.forget_gives();
        std::mem::replace(&mut self.world, world)
    }

    /// Say and play nothing of what has not been taken yet.
    pub(crate) fn discard_output(&mut self) {
        self.out.clear();
        self.sounds.borrow_mut().effects.clear();
    }

    pub fn take_output(&mut self) -> String {
        std::mem::take(&mut self.out)
    }

    pub fn known_group(&self, group: &str) -> bool {
        KNOWN_GROUPS.contains(&group)
    }

    /// Whether a verb, as it is with they, is how an action or the verb of a
    /// relation begins.
    pub fn has_verb(&self, verb: &str) -> bool {
        let begins = |words: &str, first: &str| words.split(' ').next() == Some(first);
        let gerund = crate::english::gerund(verb);
        let relating = self.world.groups.get(RELATING[0]).into_iter().flatten();
        self.world.verbs.keys().any(|name| begins(name, &gerund)) || relating.into_iter().any(|i| begins(&self.world.defs[*i].head, verb))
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

    // The loop everything comes down to

    /// What the player typed. Only characters can get in this way.
    pub fn turn(&mut self, line: &str) -> Outcome {
        self.typed = line.trim().into();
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
        matcher.within(0, stream.len());
        let reading = self.doing(|| Did::Stage("working out what it means"));
        let found = matcher.group(self, 0, &"root".into(), 0);
        self.done(reading, &Ok(Value::Nothing));
        if let Some(signal) = matcher.fault.take() {
            return Err(signal);
        }
        let whole: Vec<Reading> = found.iter().filter(|r| r.end == stream.len()).cloned().collect();
        let far = |vm: &mut Vm| {
            let mut again = matcher.thorough();
            again.group(vm, 0, &"root".into(), 0);
            again.far
        };
        let node = match best(0, &whole) {
            None => {
                let far = far(self);
                return self.misunderstand(&stream, far, None);
            }
            Some(reading) => settled(&self.world, &reading.node),
        };
        if let Some(choice) = find_choice(&node) {
            let far = far(self);
            return self.misunderstand(&stream, far, Some(choice));
        }
        let outer = std::mem::replace(&mut self.stream, stream);
        let running = self.doing(|| Did::Stage("doing it"));
        let result = self.eval(&node, Mode::Assert);
        self.done(running, &result);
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
        } else if far.all {
            "all"
        } else if far.scope.is_some() {
            "scope"
        } else {
            "sentence"
        };
        let rest: Vec<Sym> = stream[from.min(stream.len())..].iter().copied().filter(|c| *c >= 0).collect();
        let text = |t: &str| Value::Text(t.into());
        let report = Value::list(vec![
            text(reason),
            text(far.scope.as_deref().unwrap_or("")),
            text(&show(&self.world, &rest)),
            Value::list(choices),
            Value::Number(from as i64),
            Value::Number(to as i64),
            Value::Stream(stream.clone()),
            text(line.trim()),
        ]);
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

    // Conditions and rules

    /// Run something for its value while matching, when nothing may
    /// change.
    pub fn look(&mut self, node: &Node) -> Outcome {
        self.matching += 1;
        let result = self.eval(node, Mode::Evaluate);
        self.matching -= 1;
        result
    }

    /// The same for a packet.
    pub fn look_at(&mut self, value: Value) -> Outcome {
        self.matching += 1;
        let result = self.run(value);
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

    /// Ask a condition about a thing.
    pub(crate) fn matching_with(&mut self, object: u32, test: Value) -> Result<bool, Signal> {
        self.matching += 1;
        let result = self.run_about(Value::Object(object), test, Mode::Evaluate);
        self.matching -= 1;
        self.tested(&result?)
    }

    /// Run those of some rules whose conditions are true, and give whether
    /// one took the place of the rest. A rule is a list of its condition,
    /// its body, and whether it does that; the newest is first. They are
    /// put in order from the closest, or the newest where neither of two is
    /// closer, and one that says `instead` replaces all that come after it
    /// there. All of that is settled before any runs. They can then be run
    /// from the other end.
    pub(crate) fn follow(&mut self, rules: &Items, general_first: bool) -> Result<bool, Signal> {
        struct Live {
            test: Rc<Code>,
            body: Value,
            instead: bool,
            named: BTreeMap<Name, Value>,
        }
        let mut live: Vec<Live> = Vec::new();
        for rule in rules {
            let Value::List(parts) = rule else { return fault("a rule has to be a list") };
            let (Some(Value::Code(test)), Some(body), Some(instead), 3) = (parts.front(), parts.get(1), parts.get(2), parts.len()) else {
                return fault("a rule has to be a list of a condition, a body, and whether it is instead of others");
            };
            self.named.clear();
            let result = self.run_code(test, None, Mode::Evaluate)?;
            if self.tested(&result)? {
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
            self.run_in(rule.body, Mode::Assert)?;
        }
        Ok(replaced)
    }

    /// Whether anything done since a turn passes a test, the latest first.
    /// The test is run with the variables at `places` as they were then.
    pub(crate) fn recall(&mut self, tried: bool, since: i64, places: &Items, test: &Value) -> Result<bool, Signal> {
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
            if self.tested(&result?)? {
                self.struck |= deed.what == now;
                self.only_current = only_current;
                return Ok(true);
            }
        }
        self.only_current = only_current;
        Ok(false)
    }

    /// Run a packet with something else as `it`.
    pub(crate) fn run_about(&mut self, it: Value, packet: Value, mode: Mode) -> Outcome {
        let outer = (self.world.it.replace(it), self.item.take());
        let result = self.run_in(packet, mode);
        (self.world.it, self.item) = outer;
        result
    }

    /// Run a test of something, which leaves `it` as whatever it was.
    pub(crate) fn run_of(&mut self, item: Value, packet: Value, mode: Mode) -> Outcome {
        let outer = self.item.replace(item);
        let result = self.run_in(packet, mode);
        self.item = outer;
        result
    }

    /// What is being tested, which is `it` unless something has said.
    pub(crate) fn tested_item(&self) -> Value {
        self.item.as_ref().or(self.world.it.as_ref()).cloned().unwrap_or(Value::Nothing)
    }

    pub fn scope_things(&mut self, scope: &str) -> Result<Vec<u32>, Signal> {
        let def = self.world.scopes[scope];
        self.matching += 1;
        let result = self.call(def, Vec::new(), Mode::Evaluate);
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

    /// Whether what a pattern's holes hold passes its guard.
    pub fn passes(&mut self, guard: usize, args: &[(Name, Arg)]) -> Result<bool, Signal> {
        self.matching += 1;
        let values: Result<Vec<Value>, Signal> = args.iter().map(|(_, arg)| match arg {
            Arg::Run(node) => self.eval(node, Mode::Evaluate),
            Arg::Unrun(node) => Ok(Value::Code(Rc::new(Code::of(node)))),
        }).collect();
        let result = values.and_then(|values| self.call(guard, values, Mode::Evaluate));
        self.matching -= 1;
        self.tested(&result?)
    }

    // Asking about code

    /// Whether what a definition comes to is something that is so or not,
    /// rather than something done.
    pub fn is_fact(&mut self, index: usize) -> bool {
        let mut at = index;
        for _ in 0..20 {
            let Ok(mut node) = self.compiled(at) else { return false };
            loop {
                node = match &*node {
                    Node::Line(_, inner) => inner.clone(),
                    Node::Block(nodes) if nodes.len() == 1 => nodes[0].clone(),
                    Node::Call { def, .. } => {
                        at = *def;
                        break;
                    }
                    Node::Host { name, .. } => return matches!(name, HostCall::Fact | HostCall::And | HostCall::Not | HostCall::BeginFrom),
                    _ => return false,
                };
            }
        }
        false
    }

    /// Whether code gives the same thing whenever it runs, so that its
    /// value can be known while source is being read. In a body, the holes
    /// have been seen to separately.
    pub fn settled(&mut self, node: &Node, in_body: bool, depth: usize) -> bool {
        match node {
            Node::Literal(_) | Node::Object(_) => true,
            Node::Local(_) | Node::Packet(_) => in_body,
            Node::Variable(_) | Node::Let(..) | Node::Place(_) | Node::Named(..) | Node::Deferred(..) | Node::Choice { .. } => false,
            Node::Passed(_) => in_body,
            Node::Packed(inner) | Node::Again(inner) | Node::Later(inner) | Node::Once(inner) => self.settled(inner, in_body, depth),
            Node::Block(nodes) | Node::List(nodes) => nodes.iter().all(|n| self.settled(n, in_body, depth)),
            Node::Line(_, inner) => self.settled(inner, in_body, depth),
            // Only asking is in question here
            Node::Host { name: HostCall::Fact | HostCall::Deed | HostCall::BeginFrom, args } => args.first().is_some_and(|n| self.settled(n, in_body, depth)),
            Node::Host { name, args } => name.is_settled() && args.iter().all(|n| self.settled(n, in_body, depth)),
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
        if whole.is_empty() && !matcher.is_thorough() {
            *matcher = matcher.thorough();
            return self.whole(matcher, start, group, locals, file, line);
        }
        let Some(reading) = best(start, &whole) else {
            let at = matcher.skip_blank(self, matcher.far.at.max(reached));
            // What did get this far, but made no sense
            let unsuited = matcher.far.unsuited.clone().filter(|(end, _)| matcher.skip_blank(self, *end) >= at);
            let rest = |m: &Matcher, from: usize| {
                let end = (from..m.input.len()).find(|p| m.input[*p] == '\n' as Sym).unwrap_or(m.input.len());
                show(&self.world, &m.input[from.min(end)..end])
            };
            let stuck = rest(matcher, at);
            let stuck = if stuck.is_empty() { "at the end".to_string() } else { format!("from \"{stuck}\"") };
            // Signals are read in root, where one can
            let misplaced = matcher.input.get(at).filter(|_| &**group != "root");
            if let Some(Meta::Named(name)) = misplaced.and_then(|sym| self.world.meta_of(*sym)) {
                return Err(format!(
                    "{file}:{}: I can't read this {stuck}. #{name} is a metacharacter, which can't go here. For an ordinary #, write \\#.\n  {}",
                    line_at(matcher, at),
                    rest(matcher, start)
                ));
            }
            let (line, rest) = (line_at(matcher, at), rest(matcher, start));
            let why = match unsuited {
                Some((_, why)) => format!("{why}."),
                None => {
                    let wanted = if matcher.far.at >= at { matcher.far.wanted.clone() } else { Vec::new() };
                    let could_end = found.iter().any(|reading| matcher.skip_blank(self, reading.end) == at);
                    self.hint(matcher, &Stuck { start, group, locals, at, could_end }, wanted)
                }
            };
            return Err(format!("{file}:{line}: I can't read this {stuck}. {why}\n  {rest}"));
        };
        // In play the newest pattern goes first, as `execute` has it
        let node = if matcher.runs_now { settled(&self.world, &reading.node) } else { reading.node.clone() };
        if let Some(Node::Choice { start, end, options }) = find_choice(&node) {
            let readings: Vec<String> = options.iter().map(|o| self.describe(o)).collect();
            return Err(format!(
                "{file}:{}: \"{}\" could mean more than one thing: {}.",
                line_at(matcher, *start),
                show(&self.world, &matcher.input[*start..*end]),
                readings.join("; or ")
            ));
        }
        self.remember(&node).map_err(|message| format!("{file}:{}: {message}", line_at(matcher, start)))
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

    /// Whether what a condition came to is true. An object isn't a condition,
    /// and is nearly always half of one: "the ruby or the opal is lit" is
    /// read as "the ruby, or the opal is lit".
    pub fn tested(&self, value: &Value) -> Result<bool, Signal> {
        if let Value::Object(id) = value {
            let name = &self.world.objects[*id as usize].name;
            return fault(format!(
                "{name} is an object, which can't be true or false. Each side of an \"and\" or an \"or\" needs a condition of its own: {name} is lit or the lamp is lit. To test whether there is an object, use \"exists\": {name} exists"
            ));
        }
        Ok(self.truth(value))
    }

    pub fn render(&mut self, value: &Value) -> Result<String, Signal> {
        let mut out = String::new();
        // Nothing in this is printed yet, and places in it aren't places in
        // what is
        let outer = (self.number, self.respelled);
        let result = self.render_into(value, &mut out, false);
        (self.number, self.respelled) = outer;
        result?;
        Ok(out)
    }

    /// Unravel a value into text. When saying, whatever fills a hole at the
    /// start of a sentence gets a capital.
    pub(crate) fn render_into(&mut self, value: &Value, out: &mut String, saying: bool) -> Result<(), Signal> {
        match value {
            Value::Nothing => {}
            Value::Bool(truth) => out.push_str(if *truth { "true" } else { "false" }),
            Value::Number(number) => {
                self.number = Some(*number);
                out.push_str(&number.to_string());
            }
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
                self.make_plural = false;
                let value = self.run(value.clone())?;
                if std::mem::take(&mut self.make_plural) {
                    self.respelled = Some(english::make_plural(out, &self.world.nouns));
                }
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
                // One can have itself in it
                self.deeper()?;
                let outer = (self.world.it.clone(), self.item.clone());
                if let Some(it) = it {
                    (self.world.it, self.item) = (Some(Value::Object(*it)), None);
                    // A description's `they` is the thing it is of
                    self.mention(*it);
                }
                for part in parts.iter() {
                    if let Value::Text(text) = part {
                        out.push_str(text);
                        continue;
                    }
                    let from = out.len();
                    let earlier = self.respelled.take();
                    let result = self.render_into(part, out, saying);
                    if result.is_err() {
                        (self.world.it, self.item) = outer;
                        self.depth -= 1;
                        return result;
                    }
                    // The word before it may have been changed, and is as it
                    // was written, capital or not
                    let respelled = self.respelled;
                    self.respelled = respelled.into_iter().chain(earlier).min();
                    if respelled.is_some_and(|at| at < from) {
                        continue;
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
                (self.world.it, self.item) = outer;
                self.depth -= 1;
            }
        }
        Ok(())
    }

    /// Note that a thing has been named, unless nothing is really being
    /// said.
    pub(crate) fn mention(&mut self, id: u32) {
        if self.matching > 0 || self.world.mentioned.last() == Some(&id) {
            return;
        }
        let mentioned = Rc::make_mut(&mut self.world.mentioned);
        mentioned.retain(|other| *other != id);
        if mentioned.len() >= MOST_MENTIONED {
            mentioned.remove(0);
        }
        mentioned.push(id);
    }

    pub(crate) fn equal(&mut self, a: &Value, b: &Value) -> Result<bool, Signal> {
        let is_text = |v: &Value| matches!(v, Value::Text(_) | Value::Quote { .. });
        if is_text(a) && is_text(b) {
            return Ok(self.render(a)? == self.render(b)?);
        }
        Ok(a == b)
    }

    // Places

    /// Read a place. A packet kept in a property runs with `it` as the
    /// object it was read from.
    pub fn get(&mut self, place: Place) -> Outcome {
        self.get_in(place, Mode::Evaluate)
    }

    pub(crate) fn get_in(&mut self, place: Place, mode: Mode) -> Outcome {
        match place {
            Place::Cell(id) => match self.world.cells.get(&id).cloned() {
                Some(value) => self.run_in(value, mode),
                None => fault("this was made by let in a block that has ended"),
            },
            Place::Variable(id) => {
                self.looked_at(Read::Variable(id));
                let value = self.world.variables[id as usize].clone();
                self.run_in(value, mode)
            }
            Place::Property(object, property) => {
                self.looked_up(object, Some(property));
                match self.world.property(object, property) {
                    Some(code @ Value::Code(_)) => {
                        let result = self.run_about(Value::Object(object), code, mode);
                        // It is said later, but is still about this
                        match result {
                            Ok(Value::Quote { parts, it: None }) => Ok(Value::Quote { parts, it: Some(object) }),
                            result => result,
                        }
                    }
                    _ if mode == Mode::Retract => fault(format!("this {}", mode.wrong())),
                    Some(Value::Quote { parts, it: None }) => Ok(Value::Quote { parts, it: Some(object) }),
                    Some(value) => Ok(value),
                    None => Ok(Value::Nothing),
                }
            }
            Place::Link(from, key, to) => {
                self.looked_at(Read::Links(from));
                match self.world.links.get(&(from, key, to)).cloned() {
                    Some(value) => self.run_in(value, mode),
                    None => self.run_in(Value::Nothing, mode),
                }
            }
        }
    }

    /// Change the list in a place. It is only copied if something else has
    /// it too, such as the last turn's snapshot.
    pub(crate) fn change_list<T>(&mut self, place: Place, call: HostCall, change: impl FnOnce(&mut Items) -> T) -> Result<T, Signal> {
        if !matches!(place, Place::Cell(_)) {
            self.before_change()?;
        }
        let held = match place {
            Place::Variable(id) => self.world.variables.get_mut(id as usize),
            Place::Cell(id) => Rc::make_mut(&mut self.world.cells).get_mut(&id),
            Place::Link(..) => None,
            Place::Property(_, key) if self.world.relation(key).is_some() => None,
            Place::Property(object, key) => {
                let held = self.world.objects[object as usize].props.get(&key);
                if matches!(held, Some(Value::List(_))) { self.world.object_mut(object).props.get_mut(&key) } else { None }
            }
        };
        if let Some(Value::List(items)) = held {
            let result = change(Rc::make_mut(items));
            match place {
                Place::Variable(id) => self.changed(Read::Variable(id))?,
                Place::Property(object, key) => self.changed(Read::Property(object, key))?,
                Place::Cell(_) | Place::Link(..) => {}
            }
            return Ok(result);
        }
        // Nothing yet, or its class's, or code that gives one
        let mut items = Args::of(call, vec![self.get(place)?]).list()?;
        let result = change(Rc::make_mut(&mut items));
        self.set(place, Value::List(items))?;
        Ok(result)
    }

    /// A number from one to another, by splitmix64.
    pub(crate) fn random(&mut self, low: i64, high: i64) -> i64 {
        self.world.random = self.world.random.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.world.random;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        let span = (high as i128 - low as i128 + 1) as u128;
        (low as i128 + ((z as u128 * span) >> 64) as i128) as i64
    }
}
