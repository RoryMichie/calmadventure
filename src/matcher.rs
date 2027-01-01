//! The matcher: which patterns could be being used, from a position in a
//! stream. Source and the player's commands are read by the same code.
//!
//! A group of patterns is matched at a position once, giving every place
//! a reading could end, with the best reading for each. Better is: more
//! literal characters; then fewer objects from scopes, so that a command
//! written out in full goes before one with a hole; then things named in
//! full; then more guards passed; then fewer objects used as conditions;
//! then fewer patterns used. Readings equal
//! in all become a `Node::Choice`. That is an error in source. In play the
//! newest pattern is used (see `settled`), and if that leaves several
//! objects it is "Which do you mean".
//!
//! Patterns that begin with a hole of their own group (`(a) + (b)`) are
//! grown from the readings already found, levels deciding what may hold
//! what. Matching reads the world and never changes it.

use crate::heads::{letters, phrase, Head, QuickMap, QuickSet, END};
use crate::hints::{Sort, Wanted, CODE, CONDITION, VALUE};
use crate::host::HostCall;
use crate::leaving::{catching, exit, to_exit};
use crate::pattern::*;
use crate::source::{says_instead, takes_values, How, Written, INSTEAD};
use crate::vm::{Signal, Vm, RELATING};
use crate::world::*;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Score {
    literal: u32,
    /// How many objects were found in scopes, by any name.
    scoped: u32,
    exact: u32,
    guards: u32,
    /// How many things are where they make no sense, but can be read: see
    /// `Vm::doubts`.
    doubts: u32,
    patterns: u32,
}

impl Score {
    fn plus(self, other: Score) -> Score {
        Score {
            literal: self.literal + other.literal,
            scoped: self.scoped + other.scoped,
            exact: self.exact + other.exact,
            guards: self.guards + other.guards,
            doubts: self.doubts + other.doubts,
            patterns: self.patterns + other.patterns,
        }
    }

    fn literal(count: usize) -> Score {
        Score { literal: count as u32, ..Score::default() }
    }

    pub fn rank(self) -> (u32, std::cmp::Reverse<u32>, u32, u32, std::cmp::Reverse<(u32, u32)>) {
        (self.literal, std::cmp::Reverse(self.scoped), self.exact, self.guards, std::cmp::Reverse((self.doubts, self.patterns)))
    }

    /// Why something else was the better reading, or nothing if it wasn't.
    pub fn beaten_by(self, best: Score) -> Option<String> {
        let more = |what: &str, best: u32, own: u32| Some(format!("the other has more {what}, {best} to {own}"));
        if self.rank() >= best.rank() {
            None
        } else if best.literal != self.literal {
            more("of its own letters", best.literal, self.literal)
        } else if best.scoped != self.scoped {
            Some(format!("the other has fewer objects in its holes, {} to {}", best.scoped, self.scoped))
        } else if best.exact != self.exact {
            more("objects named in full", best.exact, self.exact)
        } else if best.guards != self.guards {
            more("conditions met", best.guards, self.guards)
        } else if best.doubts != self.doubts {
            Some("this one has an object as a condition".into())
        } else {
            Some(format!("the other takes fewer patterns, {} to {}", best.patterns, self.patterns))
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    pub end: usize,
    pub level: Level,
    pub score: Score,
    pub node: Rc<Node>,
    /// Where what follows its first hole begins, which for a fact is where
    /// its verb does.
    verb: usize,
}

/// Groups where `is` can be written `are`, as in "the guards are asleep".
const SAYS_IS: [&str; 2] = ["phrase", "declaration"];

/// Those that can have `not` after them.
const VERBS: [&str; 6] = ["is", "are", "was", "were", "has", "have"];

/// Whether a pattern is only this name.
fn is_spelt(elems: &[Elem], name: &str) -> bool {
    let mut left = name.chars();
    let is_next = |elem: &Elem| match elem {
        Elem::Literal(text) => text.iter().all(|c| left.next().is_some_and(|l| l as Sym == *c)),
        Elem::Space => left.next() == Some(' '),
        _ => false,
    };
    elems.iter().all(is_next) && left.next().is_none()
}

/// What a verb of a pattern can be written as for something plural.
/// This is asked wherever a word doesn't match, so it makes nothing.
pub fn plural_of(verb: &[Sym]) -> Option<&'static str> {
    if !(2..=3).contains(&verb.len()) {
        return None;
    }
    let is = |one: &str| one.len() == verb.len() && one.chars().zip(verb).all(|(a, b)| a as Sym == *b);
    [("is", "are"), ("was", "were"), ("has", "have")].iter().find(|(one, _)| is(one)).map(|(_, many)| *many)
}

/// How far the best attempt got, for saying what went wrong.
#[derive(Debug, Clone, Default)]
pub struct Far {
    pub at: usize,
    pub wanted: Vec<Wanted>,
    /// The scope that had nothing to match, if that is what stopped it.
    pub scope: Option<Name>,
    /// Whether it was given `all` where only one thing can go.
    pub all: bool,
    /// Where the longest reading ended that had something in it of a kind
    /// that can't go there, and what was wrong with it. See `gives`.
    pub unsuited: Option<(usize, String)>,
}

pub const ARTICLES: &[&str] = &["the", "a", "an", "some"];
const MAX_NAME_WORDS: usize = 8;

/// An element of a pattern that there was nothing left for.
#[derive(Debug, Clone)]
pub struct Stop {
    pub def: usize,
    pub elem: usize,
    /// The holes around it, for `names_in_force`.
    pub locals: usize,
    /// Whether a statement would begin there.
    pub opens: bool,
}

/// A position, a group, and which locals are in force.
type Key = (usize, Name, usize);

/// What a group was found to be somewhere.
struct Known {
    group: Name,
    locals: usize,
    found: Rc<Vec<Reading>>,
    /// Whether that came of asking for something still being matched, whose
    /// answer could change.
    unsettled: bool,
}

/// The patterns of a group tried at a place, for when it is gone over again.
#[derive(Default)]
struct Tried {
    any: bool,
    /// Which each is, what came of it, and whether that could change.
    heads: Vec<(usize, Vec<Reading>, bool)>,
}

pub struct Matcher {
    pub input: Rc<Vec<Sym>>,
    pub far: Far,
    pub fault: Option<Signal>,
    /// Whether what is matched runs at once, as a command does, so that
    /// guards can look at the world.
    pub runs_now: bool,
    /// Where in the file the stream comes from: the line it starts on, and
    /// where its lines end.
    lines: (usize, Rc<Vec<usize>>),
    /// The latest that what is matched at the start may group, for when
    /// anything later would only be thrown away.
    most: Level,
    /// The same as a reading's, for the pattern being matched.
    verb: usize,
    /// Where the statement of a block being matched begins.
    statement: Option<usize>,
    /// What each group was found to be, by place.
    memo: QuickMap<usize, Vec<Known>>,
    /// Goes up whenever something is given an answer that may yet change.
    unsettled: usize,
    /// Whether to try even what can't match, so that `far` has all that
    /// could have come next. Only a mistake needs that.
    thorough: bool,
    /// Where what is being matched begins, and that in lower case, and which
    /// letters it has.
    from: usize,
    lowered: Vec<Sym>,
    letters: u64,
    /// One past the last place each word asked about begins there, or 0.
    last: QuickMap<Name, usize>,
    /// What a `declarations` hole matches each statement in it with.
    pub pass: Name,
    /// What had nothing left for it, while someone wants to know.
    pub stops: Option<Vec<Stop>>,
    nothing: Rc<Vec<Reading>>,
    busy: QuickSet<Key>,
    /// What a group being matched has given so far, for when matching it
    /// comes back to itself, and which ones have.
    seeds: QuickMap<Key, Rc<Vec<Reading>>>,
    asked_again: QuickSet<Key>,
    /// Where a new name starting at a place could end. Many patterns begin
    /// with one, and working it out goes through them all.
    fresh: HashMap<usize, Vec<usize>>,
    /// What `words` has found, by place, as many holes ask in the same one.
    split: RefCell<HashMap<usize, Rc<Vec<(usize, String)>>>>,
    /// The hole names in force, by number. The first is none.
    locals: Vec<Vec<Name>>,
    in_scope: HashMap<Name, Rc<Vec<u32>>>,
}

fn add(found: &mut Vec<Reading>, start: usize, new: Reading) {
    let Some(old) = found.iter_mut().find(|r| r.end == new.end && r.level == new.level) else {
        found.push(new);
        return;
    };
    match new.score.rank().cmp(&old.score.rank()) {
        std::cmp::Ordering::Greater => *old = new,
        std::cmp::Ordering::Less => {}
        std::cmp::Ordering::Equal => old.node = either(start, new.end, &old.node, &new.node),
    }
}

/// One node standing for both readings.
fn either(start: usize, end: usize, a: &Rc<Node>, b: &Rc<Node>) -> Rc<Node> {
    let mut options: Vec<Rc<Node>> = Vec::new();
    for node in [a, b] {
        match &**node {
            Node::Choice { options: more, .. } => options.extend(more.iter().cloned()),
            _ => options.push(node.clone()),
        }
    }
    let mut unique: Vec<Rc<Node>> = Vec::new();
    for option in options {
        if !unique.contains(&option) {
            unique.push(option);
        }
    }
    if unique.len() == 1 { unique.remove(0) } else { Rc::new(Node::Choice { start, end, options: unique }) }
}

/// Whether something could go in the last hole of a pattern.
fn suits(vm: &mut Vm, def: usize, args: &mut Vec<(Name, Arg)>, hole: &Name, arg: &Arg) -> bool {
    args.push((*hole, arg.clone()));
    let suits = vm.unsuited(def, args).is_none();
    args.pop();
    suits
}

impl Matcher {
    pub fn new(input: Rc<Vec<Sym>>, locals: Vec<Name>) -> Matcher {
        Matcher {
            from: 0,
            lowered: Vec::new(),
            letters: u64::MAX,
            last: Default::default(),
            input,
            far: Far::default(),
            fault: None,
            runs_now: false,
            lines: (0, Rc::default()),
            most: Level::MAX,
            verb: 0,
            statement: None,
            memo: Default::default(),
            unsettled: 0,
            thorough: false,
            stops: None,
            pass: "declaration".into(),
            nothing: Rc::default(),
            busy: Default::default(),
            seeds: Default::default(),
            asked_again: Default::default(),
            fresh: HashMap::new(),
            split: RefCell::default(),
            locals: vec![Vec::new(), locals],
            in_scope: HashMap::new(),
        }
    }

    /// Say which line the stream starts on, so that statements know theirs.
    pub fn from_line(mut self, line: usize, breaks: Rc<Vec<usize>>) -> Matcher {
        self.lines = (line, breaks);
        self
    }

    /// Say that only the statement at `start` is to be matched, so that
    /// patterns with words it hasn't got can be passed over.
    pub fn only(&mut self, vm: &mut Vm, start: usize) {
        let end = self.statement_end(vm, start, None);
        self.within(start, end);
    }

    /// The same for what is between two places.
    pub fn within(&mut self, start: usize, end: usize) {
        self.from = start;
        self.lowered = self.input[start..end].iter().map(|c| lower(*c)).collect();
        self.letters = letters(&self.lowered);
        self.last.clear();
    }

    /// Whether some word a pattern needs is nowhere from here on.
    fn lacks(&mut self, head: &Head, pos: usize) -> bool {
        // A block that isn't closed can go on past the end of its statement,
        // and what is there hasn't been looked at
        if self.thorough || pos >= self.from + self.lowered.len() {
            return false;
        }
        head.needs.iter().any(|need| {
            if need.letters & !self.letters != 0 {
                return true;
            }
            let last = *self.last.entry(need.word).or_insert_with(|| {
                let place = self.lowered.windows(need.text.len()).rposition(|w| w == need.text);
                place.map_or(0, |p| p + self.from + 1)
            });
            last <= pos
        })
    }

    /// Another for the same stream, that will find all that could have come
    /// where this one stopped.
    pub fn thorough(&self) -> Matcher {
        let mut other = Matcher::new(self.input.clone(), self.locals[1].clone());
        (other.runs_now, other.lines, other.thorough) = (self.runs_now, self.lines.clone(), true);
        other
    }

    /// The same one, to find all that could go on from the end of its stream.
    pub fn listing(mut self) -> Matcher {
        (self.thorough, self.stops) = (true, Some(Vec::new()));
        self
    }

    /// Another for a stream that is this one with something changed in it.
    pub fn changed(&self, input: Vec<Sym>) -> Matcher {
        let mut other = Matcher::new(Rc::new(input), self.locals[1].clone());
        other.runs_now = self.runs_now;
        other
    }

    /// The names of the holes around a statement.
    pub fn names_in_force(&self, locals: usize) -> &[Name] {
        &self.locals[locals]
    }

    pub fn is_thorough(&self) -> bool {
        self.thorough
    }

    /// The line something is on, or 0 where that isn't known.
    fn line_at(&self, pos: usize) -> u32 {
        if self.lines.0 == 0 { 0 } else { (self.lines.0 + self.lines.1.partition_point(|b| *b < pos)) as u32 }
    }

    fn at(&self, pos: usize) -> Option<Sym> {
        self.input.get(pos).copied()
    }

    fn is(&self, pos: usize, c: char) -> bool {
        self.at(pos) == Some(c as Sym)
    }

    /// Whether a word runs on across this position. A hyphen before a
    /// letter is part of a word: gen-actor.
    fn joined(&self, pos: usize) -> bool {
        if pos == 0 || !is_word(self.input[pos - 1]) {
            return false;
        }
        let word_at = |p| self.at(p).is_some_and(is_word);
        word_at(pos)
            || (self.is(pos, '-') && self.at(pos + 1).and_then(char_of).is_some_and(|c| c.is_alphabetic()))
    }

    fn note(&mut self, pos: usize, wanted: impl FnOnce() -> Wanted, scope: Option<&Name>) {
        if pos > self.far.at {
            self.far = Far { at: pos, unsuited: self.far.unsuited.take(), ..Far::default() };
        }
        if pos == self.far.at {
            let wanted = wanted();
            match self.far.wanted.iter_mut().find(|old| old.text == wanted.text) {
                // The likeliest reason to want it is the one that counts
                Some(old) if old.sort == Sort::Opening || old.matched < wanted.matched => *old = wanted,
                Some(_) => {}
                None => self.far.wanted.push(wanted),
            }
            if let Some(scope) = scope {
                self.far.scope = Some(scope.clone());
            }
        }
    }

    // Moving over space

    /// Past any space, and past line ends too if the next line with anything
    /// on it goes on with this one.
    pub fn skip_blank(&mut self, vm: &mut Vm, pos: usize) -> usize {
        let pos = self.skip_space(vm, pos);
        if !self.is(pos, '\n') {
            return pos;
        }
        let next = self.skip_lines(vm, pos);
        if self.continues(vm, next) { next } else { pos }
    }

    /// Whether what is at `pos`, the start of a line, is in `continuing`,
    /// as `else` is.
    fn continues(&mut self, vm: &mut Vm, pos: usize) -> bool {
        if !self.at(pos).is_some_and(|c| could_start(vm, "continuing", c)) {
            return false;
        }
        // That a line doesn't begin with one is no mistake
        let far = std::mem::take(&mut self.far);
        let found = self.longest(vm, pos, "continuing").is_some();
        self.far = far;
        found
    }

    fn skip_space(&mut self, vm: &mut Vm, mut pos: usize) -> usize {
        loop {
            match self.at(pos) {
                Some(c) if is_blank(c) => pos += 1,
                Some(c) if could_start(vm, "whitespace", c) => match self.longest(vm, pos, "whitespace") {
                    Some(end) if end > pos => pos = end,
                    _ => return pos,
                },
                _ => return pos,
            }
        }
    }

    pub fn skip_lines(&mut self, vm: &mut Vm, mut pos: usize) -> usize {
        loop {
            pos = self.skip_space(vm, pos);
            if !self.is(pos, '\n') {
                return pos;
            }
            pos += 1;
        }
    }

    pub fn longest(&mut self, vm: &mut Vm, pos: usize, group: &str) -> Option<usize> {
        self.group(vm, pos, &group.into(), 0).iter().map(|r| r.end).max()
    }

    /// The end of the statement at `pos`, without understanding it: the
    /// first line end that no `delimited` pattern (a string, a block) covers
    /// and that has nothing `continuing` (an `else`) after it.
    pub fn statement_end(&mut self, vm: &mut Vm, mut pos: usize, stop: Option<&[Sym]>) -> usize {
        loop {
            pos = self.skip_blank(vm, pos);
            let Some(c) = self.at(pos) else { return pos };
            if c == '\n' as Sym || stop.is_some_and(|s| self.literal(pos, s)) {
                return pos;
            }
            let covered = if could_start(vm, "delimited", c) { self.longest(vm, pos, "delimited") } else { None };
            pos = covered.filter(|end| *end > pos).unwrap_or(pos + 1);
        }
    }

    /// Where the statement at `pos` has `instead` as its last word, if it
    /// does and there is something before it.
    pub fn ends_instead(&mut self, vm: &mut Vm, start: usize) -> Option<usize> {
        let mut pos = start;
        loop {
            let before = pos;
            pos = self.skip_blank(vm, pos);
            let c = self.at(pos).filter(|c| *c != '\n' as Sym)?;
            if pos > start && (pos > before || !self.joined(pos)) && self.is_instead(pos) && self.ends_line(vm, pos + INSTEAD.len()) {
                return Some(pos);
            }
            let covered = if could_start(vm, "delimited", c) { self.longest(vm, pos, "delimited") } else { None };
            pos = covered.filter(|end| *end > pos).unwrap_or(pos + 1);
        }
    }

    fn is_instead(&self, pos: usize) -> bool {
        self.spells(pos, INSTEAD) && !self.at(pos + INSTEAD.len()).is_some_and(is_word)
    }

    pub fn ends_line(&mut self, vm: &mut Vm, pos: usize) -> bool {
        let pos = self.skip_blank(vm, pos);
        self.at(pos).is_none() || self.is(pos, '\n')
    }

    fn literal(&self, pos: usize, text: &[Sym]) -> bool {
        self.input.len() >= pos + text.len() && text.iter().zip(&self.input[pos..]).all(|(a, b)| *a == lower(*b))
    }

    /// The same for text that isn't a stream.
    fn spells(&self, pos: usize, text: &str) -> bool {
        text.chars().enumerate().all(|(i, c)| self.at(pos + i).is_some_and(|s| lower(s) == c as Sym))
    }

    /// Every run of whole words from `pos`: where each ends, its words
    /// lower-cased with one space between, and how many there are.
    fn words(&self, start: usize) -> Rc<Vec<(usize, String)>> {
        if let Some(known) = self.split.borrow().get(&start) {
            return known.clone();
        }
        let found = Rc::new(self.split_words(start));
        self.split.borrow_mut().insert(start, found.clone());
        found
    }

    fn split_words(&self, start: usize) -> Vec<(usize, String)> {
        let mut found: Vec<(usize, String)> = Vec::new();
        let mut text = String::new();
        let mut pos = start;
        if self.joined(start) {
            return found;
        }
        while found.len() < MAX_NAME_WORDS {
            let begun = pos;
            while self.at(pos).is_some_and(is_word) || (pos > begun && self.is(pos, '-') && self.joined(pos)) {
                if let Some(c) = char_of(lower(self.input[pos])) {
                    text.push(c);
                }
                pos += 1;
            }
            if pos == begun {
                break;
            }
            found.push((pos, text.clone()));
            text.push(' ');
            let after = pos;
            while self.at(pos).is_some_and(is_blank) {
                pos += 1;
            }
            if pos == after {
                break;
            }
        }
        found
    }

    /// Where the words begin once any article is passed over.
    fn past_article(&self, pos: usize, articles: &[&str]) -> Option<usize> {
        let words = self.words(pos);
        let (end, first) = words.first()?;
        if words.len() < 2 && !self.at(end + 1).is_some_and(|c| c < 0) {
            return None;
        }
        if !articles.contains(&first.as_str()) {
            return None;
        }
        let mut pos = *end;
        while self.at(pos).is_some_and(is_blank) {
            pos += 1;
        }
        Some(pos)
    }

    // Groups

    pub fn group(&mut self, vm: &mut Vm, pos: usize, group: &Name, locals: usize) -> Rc<Vec<Reading>> {
        if !self.thorough && !vm.heads(group).first.has(self.at(pos).map_or(END, lower)) {
            return self.nothing.clone();
        }
        crate::stop::check();
        let key = (pos, group.clone(), locals);
        if let Some(known) = self.memo.get(&pos).into_iter().flatten().find(|k| k.group == *group && k.locals == locals) {
            self.unsettled += known.unsettled as usize;
            return known.found.clone();
        }
        if self.fault.is_some() {
            return Rc::new(Vec::new());
        }
        if self.busy.contains(&key) {
            // This group is being matched here already: a phrase can begin
            // with a place, which begins with a phrase. Answer with what
            // is known so far, and have it asked again.
            let so_far = self.seeds.get(&key).cloned().unwrap_or_default();
            self.asked_again.insert(key);
            self.unsettled += 1;
            return so_far;
        }
        self.busy.insert(key.clone());
        let before = self.unsettled;
        let mut tried = Tried::default();
        let mut found;
        loop {
            found = Rc::new(if vm.world.scopes.contains_key(group) {
                self.scope(vm, pos, group, locals)
            } else {
                self.patterns(vm, pos, group, locals, &mut tried)
            });
            if !self.asked_again.remove(&key) || self.seeds.get(&key).map_or(found.is_empty(), |seed| *seed == found) {
                break;
            }
            // What was learnt here from the old answer is out of date
            if let Some(known) = self.memo.get_mut(&pos) {
                known.retain(|k| !k.unsettled);
            }
            self.seeds.insert(key.clone(), found.clone());
        }
        self.busy.remove(&key);
        self.seeds.remove(&key);
        // If all it asked for was itself, that is settled now
        let unsettled = self.unsettled > before && !self.asked_again.is_empty();
        self.memo.entry(pos).or_default().push(Known { group: *group, locals, found: found.clone(), unsettled });
        found
    }

    fn patterns(&mut self, vm: &mut Vm, pos: usize, group: &Name, locals: usize, tried: &mut Tried) -> Vec<Reading> {
        let heads = vm.heads(group);
        if heads.plain.is_empty() && heads.growing.is_empty() && !vm.known_group(group) {
            self.fault = Some(Signal::Fault(format!("there is no kind of hole or scope called \"{group}\"")));
            return Vec::new();
        }
        let most = if pos == 0 { self.most } else { Level::MAX };
        let plain = if self.thorough { heads.plain.clone() } else { heads.starting(self.at(pos).unwrap_or(END)) };

        let mut found: Vec<Reading> = Vec::new();
        if !tried.any {
            tried.any = true;
            let could = (0..plain.len()).filter(|i| plain[*i].def.level <= most && !self.lacks(&plain[*i], pos));
            tried.heads = could.map(|i| (i, Vec::new(), true)).collect();
        }
        for (i, readings, unsettled) in &mut tried.heads {
            if *unsettled {
                let (head, before) = (&plain[*i], self.unsettled);
                readings.clear();
                self.sequence(vm, (head.index, &head.def), group, 0, pos, locals, &mut Vec::new(), Score::default(), readings, pos);
                *unsettled = self.unsettled > before;
            }
            for reading in readings.iter() {
                add(&mut found, pos, reading.clone());
            }
        }
        if group == phrase() {
            self.name(vm, pos, locals, &mut found);
            self.host_call(vm, pos, locals, &mut found);
            if let Some(written) = vm.written(self, pos) {
                if let Err(message) = written.and_then(|written| self.defined(vm, pos, written, locals, &mut found)) {
                    self.fault.get_or_insert(Signal::Fault(message));
                }
            }
        }

        // Growing always goes forward, so once everything ending earlier
        // has been grown, what ends here is final
        let mut ready: BTreeMap<usize, Vec<Reading>> = BTreeMap::new();
        for reading in found {
            let at = ready.entry(reading.end).or_default();
            add(at, pos, reading);
        }
        let mut done: Vec<Reading> = Vec::new();
        while let Some((end, readings)) = ready.pop_first() {
            let growing = if self.thorough || heads.growing.is_empty() {
                heads.growing.clone()
            } else {
                let after = self.skip_blank(vm, end);
                heads.following(self.at(end).unwrap_or(END), self.at(after).unwrap_or(END))
            };
            for reading in readings {
                for head in growing.iter().filter(|h| h.def.level <= most) {
                    if self.lacks(head, end) {
                        continue;
                    }
                    let def = &head.def;
                    let Some(Elem::Hole { name, kind: Kind::Group { unrun, binding, .. } }) = def.elems.first() else { continue };
                    if reading.level > def.level || reading.end == pos || (*binding != Binding::Any && !binding.fits(reading.level)) {
                        continue;
                    }
                    let arg = if *unrun { Arg::Unrun(reading.node.clone()) } else { Arg::Run(reading.node.clone()) };
                    let mut grown = Vec::new();
                    self.sequence(vm, (head.index, def), group, 1, reading.end, locals, &mut vec![(name.clone(), arg)], reading.score, &mut grown, pos);
                    for new in grown {
                        if new.end > reading.end {
                            add(ready.entry(new.end).or_default(), pos, new);
                        }
                    }
                }
                done.push(reading);
            }
        }
        done
    }

    /// What one pattern makes of a place, whatever the rest of its group
    /// would. This is for asking why something wasn't chosen.
    pub fn alone(&mut self, vm: &mut Vm, index: usize, pos: usize) -> Vec<Reading> {
        let def = vm.world.defs[index].clone();
        let mut found = Vec::new();
        self.sequence(vm, (index, &def), &def.group, 0, pos, 0, &mut Vec::new(), Score::default(), &mut found, pos);
        found
    }

    /// Match a pattern's elements from the `i`th, adding every reading.
    #[allow(clippy::too_many_arguments)]
    fn sequence(
        &mut self,
        vm: &mut Vm,
        def: (usize, &Rc<Def>),
        group: &Name,
        i: usize,
        pos: usize,
        locals: usize,
        args: &mut Vec<(Name, Arg)>,
        score: Score,
        out: &mut Vec<Reading>,
        start: usize,
    ) {
        // The verb comes after the first hole, as in `(x) is lit`, unless the
        // pattern begins with a word. Then it is the first of these, as in
        // `the kettle is hot`
        let elems = &def.1.elems;
        let is_verb = |e: &Elem| matches!(e, Elem::Literal(text) if VERBS.iter().any(|verb| verb.len() == text.len() && verb.bytes().zip(text).all(|(a, b)| a as Sym == *b)));
        let is_later = i > 1 && matches!(elems[0], Elem::Literal(_)) && elems.get(i).is_some_and(is_verb) && !elems[..i].iter().any(is_verb);
        if i > 1 && !is_later {
            return self.elements(vm, def, group, i, pos, locals, args, score, out, start);
        }
        // Matching a hole matches other patterns, so this is put back
        let outer = std::mem::replace(&mut self.verb, pos);
        self.elements(vm, def, group, i, pos, locals, args, score, out, start);
        self.verb = outer;
    }

    #[allow(clippy::too_many_arguments)]
    fn elements(
        &mut self,
        vm: &mut Vm,
        def: (usize, &Rc<Def>),
        group: &Name,
        i: usize,
        pos: usize,
        locals: usize,
        args: &mut Vec<(Name, Arg)>,
        score: Score,
        out: &mut Vec<Reading>,
        start: usize,
    ) {
        let (index, elems) = (def.0, &def.1.elems);
        let Some(elem) = elems.get(i) else {
            if matches!(elems.last(), Some(Elem::Literal(_) | Elem::Either(_))) && self.joined(pos) {
                return;
            }
            // One thing where only a list can go, or the like: see `gives`
            if group == phrase() {
                // What is nearest is meant, so a story can have a routine
                // called what something in the library calls a number
                if args.is_empty() && self.locals[locals].iter().any(|name| is_spelt(elems, name)) {
                    return;
                }
            }
            // Not until the rest of it has been found, as most of what could
            // be there has no "or" after it
            let values = elems.iter().filter_map(|e| if let Elem::Hole { name, kind: Kind::Group { wants: Wants::Value, .. } } = e { Some(*name) } else { None });
            for value in values {
                let given = args.iter().find(|(name, _)| *name == value);
                if given.is_some_and(|(_, Arg::Run(node) | Arg::Unrun(node))| !vm.is_never_true(node)) {
                    return;
                }
            }
            let wants = |e: &Elem| matches!(e, Elem::Hole { kind: Kind::Group { wants: Wants::List | Wants::Object, .. }, .. });
            if group == phrase() || elems.iter().any(wants) {
                if let Some(wrong) = vm.unsuited(index, args) {
                    if self.far.unsuited.as_ref().is_none_or(|(end, _)| *end < pos) {
                        self.far.unsuited = Some((pos, wrong.told(def.1)));
                    }
                    return;
                }
            }
            let doubts = if group == phrase() { vm.doubts(index, args) } else { vm.code_doubts(index, args) };
            let Some(args) = self.guarded(vm, def.1, args, start, pos) else { return };
            let score = score.plus(Score { patterns: 1, guards: def.1.guard.is_some() as u32, doubts, ..Score::default() });
            let mut node = Rc::new(Node::Call { def: index, args });
            let once = |e: &Elem| if let Elem::Hole { name, kind: Kind::Group { once: true, .. } } = e { Some(*name) } else { None };
            let once: Vec<Name> = elems.iter().filter_map(once).collect();
            if !once.is_empty() {
                node = vm.picked_first(node, &once, &self.locals[locals], start);
            }
            add(out, start, Reading { end: pos, level: def.1.level, score, node, verb: self.verb });
            return;
        };
        if pos >= self.input.len() {
            if let Some(stops) = &mut self.stops {
                let opens = i == 0 && group == phrase() && (start == self.from || self.statement == Some(start));
                stops.push(Stop { def: index, elem: i, locals, opens });
            }
        }
        let mut next = |me: &mut Matcher, vm: &mut Vm, end: usize, more: Score, args: &mut Vec<(Name, Arg)>| {
            me.sequence(vm, def, group, i + 1, end, locals, args, score.plus(more), out, start)
        };
        match elem {
            Elem::Literal(text) => {
                if self.literal(pos, text) {
                    next(self, vm, pos + text.len(), Score::literal(text.len()), args);
                } else if let Some(plural) = plural_of(text).filter(|p| self.spells(pos, p) && !self.joined(pos + p.len()) && SAYS_IS.contains(&&**group)) {
                    // Counted as the singular is, so that a pattern that
                    // does say "are" goes before this
                    next(self, vm, pos + plural.len(), Score::literal(text.len()), args);
                } else {
                    self.note(pos, || Wanted::word(text.iter().filter_map(|c| char_of(*c)).collect(), &elems[..i], group == phrase()), None);
                }
            }
            Elem::Either(choices) => {
                for text in choices {
                    if self.literal(pos, text) && !self.joined(pos + text.len()) {
                        next(self, vm, pos + text.len(), Score::literal(text.len()), args);
                    } else {
                        self.note(pos, || Wanted::word(text.iter().filter_map(|c| char_of(*c)).collect(), &elems[..i], group == phrase()), None);
                    }
                }
            }
            Elem::Meta(sym) => {
                if self.at(pos) == Some(*sym) {
                    next(self, vm, pos + 1, Score::literal(1), args);
                } else {
                    self.note(pos, || Wanted::word(show(&vm.world, &[*sym]), &elems[..i], false), None);
                }
            }
            Elem::Space => {
                let end = self.skip_blank(vm, pos);
                if end > pos || !self.joined(pos) {
                    next(self, vm, end, Score::default(), args);
                }
            }
            Elem::Hole { name, kind } => {
                let own = |g: &Name| g == group;
                let latest = match kind {
                    Kind::Group { group: g, question: false, .. } if own(g) && (i == 0 || i + 1 == elems.len()) => {
                        let infix = i > 0 && matches!(&elems[0], Elem::Hole { kind: Kind::Group { group: g, .. }, .. } if own(g));
                        def.1.level - infix as Level
                    }
                    _ => Level::MAX,
                };
                let mut found = self.hole(vm, kind, elems, i, pos, locals, args, latest, start);
                let is_routine = i + 1 == elems.len() && latest == CALL_LEVEL && group == phrase();
                if is_routine && !found.is_empty() && !found.iter().any(|(_, arg, _)| suits(vm, index, args, name, arg)) {
                    // First of "a b" split by " ": some text has no first, so
                    // it is of as much more as it takes for there to be one
                    let mut wider = self.hole(vm, kind, elems, i, pos, locals, args, INFIX, start);
                    wider.retain(|(_, arg, _)| suits(vm, index, args, name, arg));
                    if let Some(least) = wider.iter().map(|(end, ..)| *end).min() {
                        wider.retain(|(end, ..)| *end == least);
                        found = wider;
                    }
                }
                for (end, arg, more) in found {
                    args.push((name.clone(), arg));
                    next(self, vm, end, more, args);
                    args.pop();
                }
            }
        }
    }

    /// What a pattern's holes hold, if they pass its guard. Of things
    /// that nothing had chosen between, those that pass are kept.
    fn guarded(&mut self, vm: &mut Vm, def: &Def, args: &[(Name, Arg)], start: usize, end: usize) -> Option<Vec<(Name, Arg)>> {
        let mut args = args.to_vec();
        let Some(guard) = def.guard else { return Some(args) };
        let undecided = args.iter().enumerate().find_map(|(i, (_, arg))| match arg {
            Arg::Run(node) => match &**node {
                Node::Choice { start, end, options } => Some((i, *start, *end, options.clone())),
                _ => None,
            },
            _ => None,
        });
        if let Some((i, from, to, options)) = undecided {
            let mut kept: Option<Rc<Node>> = None;
            for option in options {
                args[i].1 = Arg::Run(option.clone());
                if self.guarded(vm, def, &args, start, end).is_some() {
                    kept = Some(kept.map_or(option.clone(), |k| either(from, to, &k, &option)));
                }
            }
            let kept = kept?;
            let is_decided = !matches!(&*kept, Node::Choice { .. });
            args[i].1 = Arg::Run(kept);
            // Now that this one is known, it can narrow the others
            return if is_decided { self.guarded(vm, def, &args, start, end) } else { Some(args) };
        }
        // Several things are each tried alone. All of them means those that
        // pass, even if none do, but every one that was named has to
        let mut holes = def.elems.iter().filter_map(|e| if let Elem::Hole { kind, .. } = e { Some(kind) } else { None });
        if let Some(i) = holes.position(|kind| matches!(kind, Kind::Group { each: true, .. })) {
            let several = match &args[i].1 {
                Arg::Run(node) => match &**node {
                    Node::List(things) => Some((things.clone(), false)),
                    Node::Once(inner) => match &**inner {
                        Node::List(things) => Some((things.clone(), true)),
                        _ => None,
                    },
                    _ => None,
                },
                Arg::Unrun(_) => None,
            };
            if let Some((things, is_all)) = several {
                let mut kept = Vec::new();
                for thing in things {
                    args[i].1 = Arg::Run(thing);
                    let passed = self.guarded(vm, def, &args, start, end);
                    if self.fault.is_some() {
                        return None;
                    }
                    match passed.map(|mut args| args.swap_remove(i).1) {
                        Some(Arg::Run(thing)) => kept.push(thing),
                        _ if is_all => {}
                        _ => return None,
                    }
                }
                let kept = Rc::new(Node::List(kept));
                args[i].1 = Arg::Run(if is_all { Rc::new(Node::Once(kept)) } else { kept });
                return Some(args);
            }
        }
        // Compiling a guard, or what it calls, can come to the pattern it
        // guards: the 2 in `(n: digits) provided n mod 2 is 0`. That can't
        // be decided yet, so the pattern isn't used there
        vm.consulted += 1;
        if vm.guarding.contains(&guard) {
            return None;
        }
        vm.guarding.push(guard);
        // One from `@define` is matched already. It could use what `let`
        // made, which can change, so it is only for what is read in play
        let made = matches!(vm.world.defs[guard].body, Body::Packet(_));
        let compiled = if made { Ok(()) } else { vm.code(guard).map(|_| ()) };
        let settled = self.runs_now || (!made && vm.settled_def(guard, 0));
        vm.guarding.pop();
        if let Err(message) = compiled {
            self.fault = Some(Signal::Fault(message));
            return None;
        }
        // Source is read long before it runs, so a guard there can only
        // test what will never be different
        let known = self.runs_now
            || (settled
                && args.iter().all(|(_, arg)| match arg {
                    Arg::Run(node) | Arg::Unrun(node) => vm.settled(node, false, 0),
                }));
        if !known {
            // This says more than the rest of what could have come here
            let known = || Wanted { matched: usize::MAX, ..Wanted::described(format!("something already known, for \"{}\"", def.head), &[]) };
            self.note(end, known, None);
            return None;
        }
        match vm.passes(guard, &args) {
            Ok(true) => Some(args),
            Ok(false) => {
                self.note(start, || Wanted::described(def.head.clone(), &[]), None);
                None
            }
            Err(signal) => {
                self.fault = Some(signal);
                None
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn hole(
        &mut self,
        vm: &mut Vm,
        kind: &Kind,
        elems: &[Elem],
        i: usize,
        pos: usize,
        locals: usize,
        args: &[(Name, Arg)],
        latest: Level,
        start: usize,
    ) -> Vec<(usize, Arg, Score)> {
        let rest = &elems[i + 1..];
        let text = |me: &Matcher, end: usize| {
            let text: String = me.input[pos..end].iter().filter_map(|c| char_of(*c)).collect();
            Arg::Run(Rc::new(Node::Literal(Value::Text(text.into()))))
        };
        let none = Score::default();
        // The literal the pattern wants next, for holes that run up to it
        let follow: Option<&[Sym]> = match rest {
            [Elem::Literal(l), ..] | [Elem::Space, Elem::Literal(l), ..] => Some(l),
            _ => None,
        };
        let line_end = |me: &Matcher| (pos..me.input.len()).find(|p| me.input[*p] < 0 || me.is(*p, '\n')).unwrap_or(me.input.len());
        match kind {
            Kind::Group { group, each: true, .. } => self.several(vm, pos, group, locals),
            Kind::Group { group, unrun, binding, many: false, knowing, its, becoming, past, whose, denied, .. } => {
                let (locals, named) = match knowing {
                    // `using a, b` is what both of two earlier holes introduce
                    Some(names) => names.split(", ").fold((locals, Vec::new()), |(locals, mut named), name| {
                        let (locals, more) = self.knowing(vm, &name.into(), elems, args, locals);
                        named.extend(more);
                        (locals, named)
                    }),
                    None => (locals, Vec::new()),
                };
                let returning = matches!(kind, Kind::Group { returning: true, .. });
                let locals = if returning { self.with_exit(locals) } else { locals };
                let respelled = *its || *past || *becoming || *whose || *denied;
                // What it is about isn't written, so it isn't `it`, which
                // could be about something else: rooms where someone in it
                // is asleep
                let before = if *past { "@item() is " } else if *its { "@item() " } else if *whose { "its " } else { "" };
                // "Was not lit" denies that it was lit, and doesn't ask
                // whether it was ever otherwise
                if *past && self.literal(pos, &chars("not")) && !self.joined(pos + 3) {
                    return Vec::new();
                }
                let mut found = if respelled { self.respelled(vm, group, pos, locals, before, *becoming, *denied) } else { self.group(vm, pos, group, locals) };
                if matches!(kind, Kind::Group { wants: Wants::AboutIt, .. }) {
                    found = Rc::new(found.iter().filter(|r| vm.is_about_it(&r.node, &named)).cloned().collect());
                }
                if returning {
                    found = Rc::new(found.iter().map(|r| Reading { node: catching(vm, &r.node), ..r.clone() }).collect());
                }
                if vm.world.scopes.contains_key(group) {
                    if found.is_empty() {
                        self.note(pos, || Wanted::described(format!("something in {group}"), &elems[..i]), Some(group));
                        if self.far.at == pos && !self.words_of(vm, "everything", pos).is_empty() {
                            self.far.all = true;
                        }
                    }
                } else if found.is_empty() && &**group == "phrase" {
                    self.note(pos, || {
                        let what = match kind {
                            Kind::Group { question: true, .. } => CONDITION,
                            Kind::Group { unrun: true, .. } => CODE,
                            _ => VALUE,
                        };
                        Wanted::described(what, &elems[..i])
                    }, None);
                }
                let arg = |node: &Rc<Node>| match (*unrun, named.is_empty()) {
                    (true, true) => Arg::Unrun(node.clone()),
                    (true, false) => Arg::Unrun(Rc::new(Node::Named(named.clone(), node.clone()))),
                    (false, true) => Arg::Run(node.clone()),
                    (false, false) => Arg::Run(Rc::new(Node::Deferred(named.clone(), node.clone()))),
                };
                let fits = |level: Level| match binding {
                    // Only a fact: "whose worth" has to say what it is
                    _ if respelled => level <= COMPARISON && level > CLAUSE,
                    Binding::Any => level <= latest,
                    binding => binding.fits(level),
                };
                // One that ends a pattern takes in all it can, so that what
                // comes after `where` includes any `and`
                let least = match kind {
                    Kind::Group { question, .. } if rest.is_empty() && (*question || &**group == "tail") => found.iter().map(|r| r.end).max().unwrap_or(0),
                    _ => 0,
                };
                // Where a value is wanted, `taking` is the action, and not
                // whether it is going on
                let value = matches!(kind, Kind::Group { unrun: false, question: false, .. }) && !respelled && &**group == "phrase";
                // "Some lamps" is several of them, and not the class. "Some
                // milk" can still be the name of a thing
                let some = value && self.past_article(pos, &["some"]).is_some();
                let is_named = |r: &Reading| match *r.node {
                    Node::Object(id) if some && vm.world.plurals.values().any(|class| *class == id) => !found.iter().any(|other| other.end == r.end && !matches!(*other.node, Node::Object(_))),
                    Node::Object(_) => true,
                    _ => false,
                };
                let named = |end: usize| found.iter().any(|r| r.end == end && is_named(r));
                let wanted = |r: &Reading| !value || is_named(r) || (!named(r.end) && !matches!(*r.node, Node::Object(_)));
                // The words of a relation's verb count as names, as those of
                // an action do. Otherwise "looks up to Bob" would be looking
                let is_verb = RELATING.contains(&&**group);
                let exact = |end: usize| (pos..end).filter(|p| !is_blank(self.input[*p]) && (*p == pos || is_blank(self.input[*p - 1]))).count() as u32;
                let score = |r: &Reading| if is_verb { r.score.plus(Score { exact: exact(r.end), ..none }) } else { r.score };
                found.iter().filter(|r| fits(r.level) && r.end >= least && wanted(r)).map(|r| (r.end, arg(&r.node), score(r))).collect()
            }
            Kind::Group { group, .. } => {
                let mut items = Vec::new();
                let mut at = pos;
                let mut score = none;
                // What stops a list of these, where something does
                let stop: Name = format!("{group}-end").into();
                let stops = vm.world.groups.contains_key(&stop);
                loop {
                    if stops && !self.group(vm, at, &stop, locals).is_empty() {
                        break;
                    }
                    let found = self.group(vm, at, group, locals);
                    let Some(best) = found.iter().filter(|r| r.end > at).max_by_key(|r| (r.end, r.score.rank())) else { break };
                    items.push(best.node.clone());
                    at = best.end;
                    score = score.plus(best.score);
                }
                vec![(at, Arg::Run(Rc::new(Node::List(items))), score)]
            }
            Kind::Quality => {
                let mut found = Vec::new();
                for index in vm.world.groups.get("phrase").into_iter().flatten() {
                    let def = &vm.world.defs[*index];
                    let [Elem::Hole { name, kind: Kind::Group { unrun, .. } }, Elem::Space, Elem::Literal(is), Elem::Space, quality @ ..] = &def.elems[..] else {
                        continue;
                    };
                    if *is != chars("is") || !quality.iter().all(|e| matches!(e, Elem::Literal(_) | Elem::Space)) {
                        continue;
                    }
                    let mut end = Some(pos);
                    let mut literal = 0;
                    for elem in quality {
                        let Some(at) = end else { break };
                        end = match elem {
                            Elem::Literal(text) if self.literal(at, text) => {
                                literal += text.len();
                                Some(at + text.len())
                            }
                            Elem::Space => (at..self.input.len()).find(|p| !self.input.get(*p).copied().is_some_and(is_blank)).filter(|p| *p > at),
                            _ => None,
                        };
                    }
                    let Some(end) = end.filter(|end| !self.joined(*end)) else { continue };
                    let it = Rc::new(Node::Host { name: HostCall::Item, args: Vec::new() });
                    let it = if *unrun { Arg::Unrun(it) } else { Arg::Run(it) };
                    let node = Rc::new(Node::Call { def: *index, args: vec![(name.clone(), it)] });
                    // Not asked until it is known to be the right kind of
                    // thing, as others may have nothing it asks about
                    found.push((end, Arg::Unrun(node), Score { literal: literal as u32, patterns: 1, ..none }));
                }
                if found.is_empty() {
                    self.note(pos, || Wanted::described("a quality", &[]), None);
                }
                found
            }
            Kind::Word => {
                let word = self.words(pos).first().cloned();
                if word.is_none() {
                    self.note(pos, || Wanted::described("a word", &[]), None);
                }
                word.map(|(end, _)| (end, text(self, end), none)).into_iter().collect()
            }
            Kind::Digits => {
                let mut end = pos;
                while self.at(end).and_then(char_of).is_some_and(|c| c.is_ascii_digit()) {
                    end += 1;
                }
                if end == pos || self.joined(end) || self.joined(pos) {
                    self.note(pos, || Wanted::described("a number", &[]), None);
                    return Vec::new();
                }
                vec![(end, text(self, end), Score::literal(end - pos))]
            }
            Kind::Fresh => {
                if !self.fresh.contains_key(&pos) {
                    let has_article = self.past_article(pos, ARTICLES).is_some();
                    let mut ends = self.words(pos).to_vec();
                    if has_article {
                        ends.remove(0);
                    } else {
                        ends.retain(|(_, words)| !vm.begins_phrase(words));
                    }
                    self.fresh.insert(pos, ends.into_iter().map(|(end, _)| end).collect());
                }
                self.fresh[&pos].iter().map(|end| (*end, text(self, *end), none)).collect()
            }
            Kind::Local if self.statement != Some(start) => {
                self.note(pos, || Wanted::described("this to be a line of a block", &[]), None);
                Vec::new()
            }
            Kind::Naming | Kind::Local => self.words(pos).iter().map(|(end, _)| (*end, text(self, *end), none)).collect(),
            Kind::Doing | Kind::Does | Kind::Do | Kind::Done => {
                use crate::english::{bases, gerund, gerunds_of_participle};
                let mut found = Vec::new();
                for (end, words) in self.words(pos).iter() {
                    let end = *end;
                    let (first, rest) = words.split_once(' ').map_or((words.as_str(), String::new()), |(f, r)| (f, format!(" {r}")));
                    let names: Vec<String> = match kind {
                        Kind::Doing => vec![words.clone()],
                        Kind::Do => vec![gerund(first) + &rest],
                        // The guard takes, and the guards take
                        Kind::Does => bases(first).iter().map(String::as_str).chain([first]).map(|b| gerund(b) + &rest).collect(),
                        _ => std::iter::once(format!("has {words}")).chain(gerunds_of_participle(first).into_iter().map(|g| g + &rest)).collect(),
                    };
                    let action = names.iter().find_map(|name| vm.world.verbs.get(name).copied());
                    if let Some(id) = action {
                        // Something done goes before a thing's name
                        let score = Score { literal: words.len() as u32, exact: 1, ..none };
                        found.push((end, Arg::Run(Rc::new(Node::Object(id))), score));
                    }
                }
                if found.is_empty() {
                    self.note(pos, || Wanted::described("an action", &[]), None);
                }
                found
            }
            Kind::Raw => {
                let stop = line_end(self);
                let end = match (rest, follow) {
                    ([], _) => Some(stop),
                    ([Elem::Space, ..], Some(l)) => (pos..stop).find(|p| {
                        let mut after = *p;
                        while self.at(after).is_some_and(is_blank) {
                            after += 1;
                        }
                        after > *p && self.literal(after, l)
                    }),
                    (_, Some(l)) => (pos..stop).find(|p| self.literal(*p, l)),
                    _ => Some(stop),
                };
                end.map(|end| (end, text(self, end), none)).into_iter().collect()
            }
            Kind::Verb => {
                let end = follow.and_then(|l| (pos..line_end(self)).find(|p| self.literal(*p, l)));
                let words: String = self.input[pos..end.unwrap_or(pos)].iter().filter_map(|c| char_of(*c)).collect();
                match (end, crate::english::verb_in(&words)) {
                    // Counted as the words of an action are, so that it is
                    // no worse than asking whether that is being done. One
                    // that could be any word counts for nothing, so that it
                    // is only a verb if it can't be anything else
                    (Some(end), Some((verb, sure))) => {
                        let score = if sure || vm.has_verb(&verb) { Score { literal: (end - pos) as u32, exact: 1, ..none } } else { none };
                        vec![(end, text(self, end), score)]
                    }
                    _ => {
                        self.note(pos, || Wanted::described("a verb, such as takes", &[]), None);
                        Vec::new()
                    }
                }
            }
            // Given its variable once it is known which reading is right
            Kind::Memory => vec![(pos, Arg::Run(Rc::new(Node::Literal(Value::Nothing))), none)],
            Kind::Exit if self.joined(pos) => Vec::new(),
            Kind::Exit if self.locals[locals].contains(&exit()) => vec![(pos, Arg::Run(to_exit()), none)],
            Kind::Exit => {
                if self.far.unsuited.as_ref().is_none_or(|(end, _)| *end < pos) {
                    self.far.unsuited = Some((pos, "This isn't in a routine or a rule, so there is nothing to return from".into()));
                }
                Vec::new()
            }
            Kind::RawExcept(stops) => {
                let mut end = pos;
                while self.at(end).is_some_and(|c| c >= 0 && !stops.contains(&c)) {
                    end += 1;
                }
                if end == pos { Vec::new() } else { vec![(end, text(self, end), none)] }
            }
            Kind::Rest => {
                // Source has a newline here, and this may be a comment with
                // anything in it. A command has none, and ends with a
                // metacharacter.
                let newline = (pos..self.input.len()).find(|p| self.is(*p, '\n'));
                let end = newline.unwrap_or_else(|| line_end(self));
                vec![(end, text(self, end), none)]
            }
            Kind::Line => {
                let stop = line_end(self);
                let mut end = pos;
                let mut kept = pos;
                while end < stop {
                    let after = self.skip_blank(vm, end);
                    if after >= stop {
                        break;
                    }
                    end = after + 1;
                    kept = end;
                }
                vec![(kept, text(self, kept), none)]
            }
            Kind::Block => {
                let mut statements = Vec::new();
                let mut at = pos;
                let mut score = none;
                let mut locals = locals;
                loop {
                    at = self.skip_lines(vm, at);
                    if self.at(at).is_none() && self.stops.is_some() {
                        let outer = self.statement.replace(at);
                        self.group(vm, at, phrase(), locals);
                        self.statement = outer;
                        return Vec::new();
                    }
                    if self.at(at).is_none() || follow.is_some_and(|l| self.literal(at, l)) {
                        break;
                    }
                    let outer = self.statement.replace(at);
                    let found = self.group(vm, at, &"phrase".into(), locals);
                    self.statement = outer;
                    let mut whole = Vec::new();
                    for reading in found.iter() {
                        let end = self.skip_blank(vm, reading.end);
                        if self.at(end).is_none() || self.is(end, '\n') || follow.is_some_and(|l| self.literal(end, l)) {
                            whole.push(Reading { end, ..reading.clone() });
                        }
                    }
                    let Some(best) = best(at, &whole) else {
                        self.note(at, || Wanted::described("a statement", &[]), None);
                        for reading in found.iter() {
                            self.note(reading.end, || Wanted::described("the end of the line", &[]), None);
                        }
                        return Vec::new();
                    };
                    score = score.plus(best.score);
                    let made = made_local(vm, &best.node);
                    let line = Rc::new(Node::Line(self.line_at(at), best.node));
                    statements.push(match made {
                        Some(name) => {
                            locals = self.with_local(&name, locals);
                            Rc::new(Node::Let(name, line))
                        }
                        None => line,
                    });
                    at = best.end;
                }
                vec![(at, Arg::Unrun(Rc::new(Node::Block(statements))), score)]
            }
            Kind::Declarations => {
                let mut found = Vec::new();
                let mut at = pos;
                loop {
                    at = self.skip_lines(vm, at);
                    if self.at(at).is_none() || follow.is_some_and(|l| self.literal(at, l)) {
                        break;
                    }
                    let pass = self.pass;
                    let readings = self.group(vm, at, &pass, 0);
                    found.extend(best(at, &readings).map(|r| r.node));
                    at = self.statement_end(vm, at, follow);
                }
                vec![(at, Arg::Run(Rc::new(Node::Block(found))), none)]
            }
            Kind::Variable | Kind::Property => {
                let want_variable = *kind == Kind::Variable;
                let mut found = Vec::new();
                let any_made = want_variable && self.locals[locals].iter().any(|l| l.starts_with('='));
                for from in [Some(pos), self.past_article(pos, ARTICLES)].into_iter().flatten() {
                    for (end, words) in self.words(from).iter() {
                        let end = *end;
                        if any_made && self.locals[locals].contains(&changeable(words)) {
                            found.push((end,Arg::Run(Rc::new(Node::Place(words.as_str().into()))), Score::literal(words.len())));
                            continue;
                        }
                        let value = match vm.world.names.get(words) {
                            Some(Entity::Variable(id)) if want_variable => Value::Variable(*id),
                            Some(Entity::Property(id)) if !want_variable => Value::Property(*id),
                            _ => continue,
                        };
                        // A hole of the same name hides it
                        if want_variable && self.locals[locals].iter().any(|l| **l == *words) {
                            continue;
                        }
                        found.push((end, Arg::Run(Rc::new(Node::Literal(value))), Score::literal(words.len())));
                    }
                }
                if found.is_empty() {
                    self.note(pos, || Wanted::described(if want_variable { "a variable" } else { "a property" }, &[]), None);
                }
                found
            }
            Kind::Prefixed => self.prefixed(vm, pos, locals),
            // Only those said to be classes, so that a list can be gone
            // through by a name that isn't one
            Kind::Class => {
                let mut found = Vec::new();
                for from in [Some(pos), self.past_article(pos, ARTICLES)].into_iter().flatten() {
                    for (end, words) in self.words(from).iter() {
                        let Some(Entity::Object(id)) = vm.world.named(words) else { continue };
                        let hidden = self.locals[locals].iter().any(|l| **l == *words || *l == changeable(words));
                        if !hidden && vm.world.plurals.values().any(|class| *class == id) {
                            found.push((*end, Arg::Run(Rc::new(Node::Object(id))), Score::literal(words.len())));
                        }
                    }
                }
                if found.is_empty() {
                    self.note(pos, || Wanted::described("a class", &[]), None);
                }
                found
            }
            Kind::Symbol => match self.at(pos).and_then(|s| vm.world.meta_of(s)) {
                Some(Meta::Value(value)) => vec![(pos + 1, Arg::Run(Rc::new(Node::Literal(value.clone()))), Score::literal(1))],
                _ => Vec::new(),
            },
        }
    }

    /// Where the verb and the `not` of the first `is not`, `was not` or
    /// `has not`, or the plural of one, are in what begins here, leaving out
    /// anything in quotes or brackets.
    fn not_at(&self, pos: usize, end: usize) -> Option<(usize, usize)> {
        let not = chars("not");
        let word = |at: usize, text: &[Sym]| at + text.len() <= end && self.literal(at, text) && !self.joined(at) && !self.joined(at + text.len());
        let mut depth = 0;
        let mut quoted = false;
        let mut escaped = false;
        for p in pos..end {
            match char_of(self.input[p]).unwrap_or(' ') {
                _ if escaped => escaped = false,
                '\\' if quoted => escaped = true,
                '"' => quoted = !quoted,
                _ if quoted => {}
                '(' | '[' => depth += 1,
                ')' | ']' if depth > 0 => depth -= 1,
                ')' | ']' | '{' | '}' | ',' if depth == 0 => return None,
                'i' | 'w' | 'h' | 'a' | 'I' | 'W' | 'H' | 'A' if depth == 0 => {
                    let Some(verb) = VERBS.iter().map(|v| chars(v)).find(|v| word(p, v)) else { continue };
                    let mut at = p + verb.len();
                    while self.at(at).is_some_and(is_blank) {
                        at += 1;
                    }
                    if word(at, &not) {
                        return Some((p, at));
                    }
                }
                _ => {}
            }
        }
        None
    }

    /// Match the words of some routines and then a property, as what they give
    /// for that property of `it`. A routine can be used so if it is some words
    /// and then one hole, whatever it is for.
    fn prefixed(&mut self, vm: &mut Vm, pos: usize, locals: usize) -> Vec<(usize, Arg, Score)> {
        let heads = vm.heads(phrase());
        let plain = heads.starting(self.at(pos).unwrap_or(END));
        let mut found = Vec::new();
        for head in plain.iter().filter(|head| head.def.level == CALL_LEVEL && head.def.guard.is_none()) {
            let elems = &head.def.elems;
            let [words @ .., Elem::Space, Elem::Hole { name, kind: Kind::Group { group, unrun, many: false, each: false, question: false, knowing: None, .. } }] = &elems[..] else { continue };
            if group != phrase() {
                continue;
            }
            // Where its words could end, and how many letters they have
            let mut ends = vec![(pos, 0)];
            for elem in words {
                let mut next = Vec::new();
                for (at, count) in ends {
                    match elem {
                        Elem::Literal(text) if self.literal(at, text) => next.push((at + text.len(), count + text.len())),
                        Elem::Either(choices) => {
                            let fit = choices.iter().filter(|text| self.literal(at, text) && !self.joined(at + text.len()));
                            next.extend(fit.map(|text| (at + text.len(), count + text.len())));
                        }
                        Elem::Space if self.skip_blank(vm, at) > at => next.push((self.skip_blank(vm, at), count)),
                        _ => {}
                    }
                }
                ends = next;
            }
            for (at, count) in ends {
                let from = self.skip_blank(vm, at);
                if from == at {
                    continue;
                }
                let mut inner = self.prefixed(vm, from, locals);
                for (end, arg, score) in self.hole(vm, &Kind::Property, elems, elems.len() - 1, from, locals, &[], Level::MAX, from) {
                    let (Arg::Run(property) | Arg::Unrun(property)) = arg;
                    let address = Node::Host { name: HostCall::PropertyAddress, args: vec![Rc::new(Node::Host { name: HostCall::It, args: Vec::new() }), property] };
                    inner.push((end, Arg::Run(Rc::new(Node::Host { name: HostCall::Peek, args: vec![Rc::new(address)] })), score));
                }
                for (end, arg, score) in inner {
                    let (Arg::Run(node) | Arg::Unrun(node)) = arg;
                    let args = vec![(*name, if *unrun { Arg::Unrun(node) } else { Arg::Run(node) })];
                    if vm.unsuited(head.index, &args).is_none() {
                        let score = score.plus(Score { patterns: 1, ..Score::literal(count) });
                        found.push((end, Arg::Unrun(Rc::new(Node::Call { def: head.index, args })), score));
                    }
                }
            }
        }
        found
    }

    /// Match a group as if some of the words were others: with `@item()` or
    /// `@item() is` or `its` before it, or with the first `becomes` as `is`, or without its
    /// `not`. The rest of the line is copied with those written in.
    #[allow(clippy::too_many_arguments)]
    fn respelled(&mut self, vm: &mut Vm, group: &Name, pos: usize, locals: usize, before: &str, becoming: bool, denied: bool) -> Rc<Vec<Reading>> {
        let end = (pos..self.input.len()).find(|p| self.is(*p, '\n')).unwrap_or(self.input.len());
        let mut line = chars(before);
        let added = line.len();
        // Where a place in the copy is in the original
        let back = |p: usize| (p + pos).saturating_sub(added).max(pos);
        line.extend(&self.input[pos..end]);
        let mut least = pos;
        if becoming {
            let words = [chars("becomes"), chars("become")];
            let starts = |p: usize| {
                let whole = |word: &&Vec<Sym>| p + word.len() <= end && self.literal(p, word) && !self.joined(p + word.len());
                words.iter().find(whole).filter(|_| !self.joined(p)).map(|word| (p, word.len()))
            };
            let Some((at, length)) = (pos..end).find_map(starts) else {
                return Rc::new(Vec::new());
            };
            let at_copy = at - pos + added;
            line.splice(at_copy..at_copy + length, chars(&format!("{:length$}", "is")));
            least = at + length;
        }
        let mut verb = 0;
        if denied {
            let Some((before_not, at)) = self.not_at(pos, end) else { return Rc::new(Vec::new()) };
            verb = before_not - pos + added;
            line.splice(at - pos + added..at - pos + added + 3, chars("   "));
            least = at + 3;
        }
        let mut matcher = Matcher::new(Rc::new(line), Vec::new());
        matcher.locals = self.locals.clone();
        matcher.runs_now = self.runs_now;
        matcher.thorough = self.thorough;
        matcher.most = COMPARISON;
        matcher.within(0, matcher.input.len());
        let found = matcher.group(vm, 0, group, locals);
        let copy = matcher.input.clone();
        self.fault = self.fault.take().or(matcher.fault);
        for wanted in matcher.far.wanted {
            self.note(back(matcher.far.at), || wanted, None);
        }
        let mut found: Vec<Reading> = found.iter().filter(|r| r.end > added && back(r.end) > least).cloned().collect();
        if denied {
            // Something that isn't lit is one thing, and is not that
            // nothing is
            let finds = |node: &Node| match node {
                Node::Call { def, .. } => vm.world.defs[*def].elems.iter().any(|e| matches!(e, Elem::Hole { kind: Kind::Group { its: true, .. }, .. })),
                _ => false,
            };
            // The verb has to be its own, and not that of something in it:
            // a card that isn't red is still a card
            let own = |r: &Reading| r.verb <= verb && (r.verb..verb).all(|p| is_blank(copy[p]));
            found.retain(|r| own(r) && !finds(&r.node));
        }
        for reading in &mut found {
            reading.end = back(reading.end);
            if added > 0 {
                // Nobody wrote the `@item()`. The extra pattern lets
                // "someone takes the lamp" be about the taking, and not
                // about whether there is someone who does. A host call has
                // its last bracket left out of its score, and isn't a
                // pattern, as a word for the item would be
                let is_call = before.starts_with('@') as u32;
                let written = before.chars().filter(|c| *c != ' ').count() as u32 - is_call;
                reading.score.literal = reading.score.literal.saturating_sub(written);
                reading.score.patterns += 1 + is_call;
            }
            if find_choice(&reading.node).is_some() {
                reading.node = moved(&reading.node, &back);
            }
        }
        Rc::new(found)
    }

    /// The locals in force plus what an earlier hole introduces: the holes
    /// of the pattern in it, the fresh name in it, or what is `called`
    /// something in it. Those last are given too, since they have no value
    /// until it has run.
    fn knowing(&mut self, vm: &Vm, hole: &Name, elems: &[Elem], args: &[(Name, Arg)], locals: usize) -> (usize, Vec<Name>) {
        let given = args.iter().find(|(name, _)| name == hole);
        let Some((_, Arg::Run(node) | Arg::Unrun(node))) = given else { return (locals, Vec::new()) };
        let is_name = elems.iter().any(|e| matches!(e, Elem::Hole { name, kind: Kind::Fresh } if name == hole));
        let mut named = Vec::new();
        let new = match &**node {
            Node::Literal(Value::Text(text)) if !is_name => hole_names(text),
            Node::Literal(Value::Text(text)) => vec![plain_name(text).into()],
            _ => {
                called(vm, node, &mut named);
                named.clone()
            }
        };
        let mut all = self.locals[locals].clone();
        for name in new {
            // It may be hiding one that could be changed
            all.retain(|n| *n != changeable(&name));
            if !all.contains(&name) {
                all.push(name);
            }
        }
        (self.locals_index(all), named)
    }

    fn locals_index(&mut self, all: Vec<Name>) -> usize {
        self.locals.iter().position(|l| *l == all).unwrap_or_else(|| {
            self.locals.push(all);
            self.locals.len() - 1
        })
    }

    /// The locals in force in a body that `return` can end.
    fn with_exit(&mut self, locals: usize) -> usize {
        let mut all = self.locals[locals].clone();
        if !all.contains(&exit()) {
            all.push(exit());
        }
        self.locals_index(all)
    }

    /// The locals in force plus one made by `let`.
    fn with_local(&mut self, name: &Name, locals: usize) -> usize {
        let mut all = self.locals[locals].clone();
        for name in [name.clone(), changeable(name)] {
            if !all.contains(&name) {
                all.push(name);
            }
        }
        self.locals_index(all)
    }

    /// A name standing alone: a hole's, or a global's.
    fn name(&mut self, vm: &Vm, pos: usize, locals: usize, found: &mut Vec<Reading>) {
        for from in [Some(pos), self.past_article(pos, ARTICLES)].into_iter().flatten() {
            for (end, words) in self.words(from).iter() {
                let end = *end;
                let node = if self.locals[locals].iter().any(|l| **l == **words) {
                    Node::Local(words.as_str().into())
                } else {
                    match vm.world.named(words) {
                        Some(Entity::Object(id)) => Node::Object(id),
                        Some(Entity::Variable(id)) => Node::Variable(id),
                        Some(Entity::Property(id)) => Node::Literal(Value::Property(id)),
                        None => continue,
                    }
                };
                // A property is seldom named on its own, so a pattern with
                // its name in is preferred: "x is location of y" isn't the
                // way called location from y. A class's plural gives way too,
                // as to a routine called cards, and so does an alias
                let is_second = matches!(node, Node::Object(_)) && !vm.world.names.contains_key(words);
                let alone = (is_second || matches!(node, Node::Literal(_))) as u32;
                let score = Score { literal: words.len() as u32 - alone, patterns: 1, ..Score::default() };
                add(found, pos, Reading { end, level: PRIMARY, score, node: Rc::new(node), verb: pos });
            }
        }
        if let Some(Meta::Value(value)) = self.at(pos).and_then(|s| vm.world.meta_of(s)) {
            let score = Score { literal: 1, patterns: 1, ..Score::default() };
            add(found, pos, Reading { end: pos + 1, level: PRIMARY, score, node: Rc::new(Node::Literal(value.clone())), verb: pos });
        }
    }

    /// `@name(phrase, phrase)`.
    fn host_call(&mut self, vm: &mut Vm, pos: usize, locals: usize, found: &mut Vec<Reading>) {
        if !self.is(pos, '@') {
            return;
        }
        let Some((mut at, name)) = self.words(pos + 1).first().cloned() else { return };
        if !self.is(at, '(') {
            return;
        }
        let call = HostCall::of(&name);
        if name != "closure" && call.is_none() {
            self.note(pos + 1, || Wanted::described(format!("the name of a host call, which {name} isn't"), &[]), None);
            return;
        }
        at += 1;
        if name == "closure" {
            let from = self.past_article(at, ARTICLES).unwrap_or(at);
            let inside = self.words(from).iter().find(|(end, words)| self.is(*end, ')') && self.locals[locals].iter().any(|l| **l == **words)).cloned();
            match inside {
                Some((end, words)) => add(found, pos, Reading {
                    end: end + 1,
                    level: PRIMARY,
                    score: Score::literal(end + 1 - pos),
                    node: Rc::new(Node::Packet(words.as_str().into())),
                    verb: pos,
                }),
                None => self.note(at, || Wanted::described("the name of a hole", &[]), None),
            }
            return;
        }
        let Some(call) = call else { return };
        let mut args = Vec::new();
        let mut score = Score::literal(at - pos);
        at = self.skip_lines(vm, at);
        while !self.is(at, ')') {
            let readings = self.group(vm, at, &"phrase".into(), locals);
            let mut whole = Vec::new();
            for reading in readings.iter() {
                let end = self.skip_lines(vm, reading.end);
                if self.is(end, ',') || self.is(end, ')') {
                    whole.push(Reading { end, ..reading.clone() });
                } else {
                    self.note(end, || Wanted::described(")", &[]), None);
                }
            }
            let Some(best) = best(at, &whole) else { return };
            args.push(best.node);
            score = score.plus(best.score);
            at = best.end;
            if self.is(at, ',') {
                at = self.skip_lines(vm, at + 1);
            }
        }
        add(found, pos, Reading { end: at + 1, level: PRIMARY, score, node: Rc::new(Node::Host { name: call, args }), verb: pos });
    }

    /// A `def` inside other code, which is `@define` of what it says. Its
    /// body and its test are closures, so they can use what the code around
    /// it can. One at the top level never comes here: see `source`.
    fn defined(&mut self, vm: &mut Vm, pos: usize, written: Written, locals: usize, found: &mut Vec<Reading>) -> Result<(), String> {
        let pattern = self.input[written.head.0..written.head.1].to_vec();
        let elems = parse_pattern(&pattern, false, &vm.world.levels)?;
        if let Some(level) = &written.level {
            parse_level(level, &vm.world.levels)?;
        }
        let mut all = self.locals[locals].clone();
        for name in holes(&elems) {
            all.retain(|n| n != name && *n != changeable(name));
            all.push(*name);
        }
        let locals = self.locals_index(all);
        let literal = |value: Value| Rc::new(Node::Literal(value));
        let packed = |node: Rc<Node>| Rc::new(Node::Packed(node));

        let mut words = String::new();
        let mut test = literal(Value::Nothing);
        if let Some((whole, (from, to))) = written.test {
            words = show(&vm.world, &self.input[whole.0..whole.1]);
            let readings = self.group(vm, from, phrase(), locals);
            let whole: Vec<Reading> = readings.iter().filter(|r| self.skip_blank(vm, r.end) >= to && r.end <= to).cloned().collect();
            let Some(best) = best(from, &whole) else {
                self.note(from, || Wanted::described("a test", &[]), None);
                return Ok(());
            };
            test = packed(best.node);
        }
        takes_values(&elems, words.starts_with("when "))?;
        let locals = self.with_exit(locals);
        let bodies: Vec<(usize, Rc<Node>, Score)> = match written.body {
            None => vec![(written.end, literal(Value::Nothing), Score::default())],
            // Braces give a closure already
            Some((start, true)) => self.group(vm, start, &"tail".into(), locals).iter().map(|r| (r.end, catching(vm, &r.node), r.score)).collect(),
            Some((start, false)) => {
                let start = self.skip_blank(vm, start);
                self.group(vm, start, phrase(), locals).iter().map(|r| (r.end, packed(catching(vm, &r.node)), r.score)).collect()
            }
        };

        // An ordinary # would be read as beginning a metacharacter
        let pattern = show(&vm.world, &squared(&pattern)?.into_iter().flat_map(|sym| if sym == '#' as Sym { chars("\\#") } else { vec![sym] }).collect::<Vec<_>>());
        let text = |text: &str| literal(Value::Text(text.into()));
        // A version can say `instead` after its body as well as after its
        // test, and is kept as if it had been after the test. If the body
        // could take it too, as a rule could, it is the version's
        let mut ways: Vec<(usize, Rc<Node>, Score, String)> = Vec::new();
        for (end, body, score) in bodies {
            let after = self.skip_blank(vm, end);
            if words.starts_with("when ") && !says_instead(&words) && self.is_instead(after) {
                let score = score.plus(Score::literal(INSTEAD.len() + 1));
                ways.push((after + INSTEAD.len(), body.clone(), score, format!("{} {INSTEAD}", words.trim_end())));
            }
            ways.push((end, body, score, words.clone()));
        }
        for (end, body, score, words) in ways {
            let mut args = vec![text(&written.group), text(&pattern), body];
            let must_replace = written.how == How::Replace;
            if must_replace || written.level.is_some() || !words.is_empty() {
                args.push(text(written.level.as_deref().unwrap_or("")));
                args.push(text(&words));
                args.push(test.clone());
                args.push(literal(Value::Bool(must_replace)));
            }
            let node = Rc::new(Node::Host { name: HostCall::Define, args });
            add(found, pos, Reading { end, level: STATEMENT, score: Score::literal(written.end - pos).plus(score), node, verb: pos });
        }
        Ok(())
    }

    /// A thing in a scope, by any of its words, by a pronoun, or as a
    /// symbol already standing for it.
    fn things_in(&mut self, vm: &mut Vm, scope: &Name) -> Rc<Vec<u32>> {
        if let Some(things) = self.in_scope.get(scope) {
            return things.clone();
        }
        vm.consulted += 1;
        // Reading what a scope has in it can come to a pattern that wants
        // something in that scope. As with a guard, it isn't used there
        if vm.scoping.contains(scope) {
            return Rc::default();
        }
        vm.scoping.push(*scope);
        let things = vm.scope_things(scope);
        vm.scoping.pop();
        let things = Rc::new(things.unwrap_or_else(|signal| {
            self.fault = Some(signal);
            Vec::new()
        }));
        self.in_scope.insert(*scope, things.clone());
        things
    }

    /// Where one of the words in a group could end, if the group has any,
    /// and what follows it begins.
    fn words_of(&mut self, vm: &mut Vm, group: &str, pos: usize) -> Vec<(usize, usize, Score)> {
        if !vm.world.groups.contains_key(group) {
            return Vec::new();
        }
        let found = self.group(vm, pos, &group.into(), 0);
        found.iter().map(|r| (r.end, self.skip_blank(vm, r.end), r.score)).collect()
    }

    /// Things joined by words such as `and`: every way of reading one or
    /// more of them from here.
    fn listed(&mut self, vm: &mut Vm, pos: usize, scope: &Name, locals: usize) -> Vec<(usize, Vec<Rc<Node>>, Score)> {
        let first = self.group(vm, pos, scope, locals);
        if first.is_empty() {
            self.note(pos, || Wanted::described(format!("something in {scope}"), &[]), Some(scope));
        }
        let mut found = Vec::new();
        for reading in first.iter() {
            found.push((reading.end, vec![reading.node.clone()], reading.score));
            let at = self.skip_blank(vm, reading.end);
            for (_, next, score) in self.words_of(vm, "and-more", at) {
                for (end, mut things, more) in self.listed(vm, next, scope, locals) {
                    things.insert(0, reading.node.clone());
                    found.push((end, things, reading.score.plus(score).plus(more)));
                }
            }
        }
        found
    }

    /// One thing from a scope, or a list of several. All of them is a list
    /// marked with `Once`, as the player didn't name what is in it.
    fn several(&mut self, vm: &mut Vm, pos: usize, scope: &Name, locals: usize) -> Vec<(usize, Arg, Score)> {
        if !vm.world.scopes.contains_key(scope) {
            self.fault = Some(Signal::Fault(format!("a hole can only say each of a scope, and there is no \"scope {scope}\"")));
            return Vec::new();
        }
        let mut found: Vec<(usize, Arg, Score)> = Vec::new();
        for (end, mut things, score) in self.listed(vm, pos, scope, locals) {
            let node = if things.len() == 1 { things.remove(0) } else { Rc::new(Node::List(things)) };
            found.push((end, Arg::Run(node), score));
        }
        let everything = self.words_of(vm, "everything", pos);
        if everything.is_empty() {
            return found;
        }
        // Which of them "all" means, where that isn't every one
        let meant: Name = format!("all-{scope}").into();
        let meant = if vm.world.scopes.contains_key(&meant) { meant } else { *scope };
        let all = self.things_in(vm, &meant);
        let but = |left_out: &[Rc<Node>]| {
            let is_out = |id: u32| left_out.iter().any(|node| match &**node {
                Node::Choice { options, .. } => options.iter().any(|o| **o == Node::Object(id)),
                node => *node == Node::Object(id),
            });
            let kept = all.iter().filter(|id| !is_out(**id)).map(|id| Rc::new(Node::Object(*id)));
            Arg::Run(Rc::new(Node::Once(Rc::new(Node::List(kept.collect())))))
        };
        for (end, next, score) in everything {
            found.push((end, but(&[]), score));
            for (_, next, more) in self.words_of(vm, "except", next) {
                for (end, things, last) in self.listed(vm, next, scope, locals) {
                    found.push((end, but(&things), score.plus(more).plus(last)));
                }
            }
        }
        found
    }

    fn scope(&mut self, vm: &mut Vm, pos: usize, scope: &Name, locals: usize) -> Vec<Reading> {
        let things = self.things_in(vm, scope);
        if self.fault.is_some() {
            return Vec::new();
        }
        let mut found = Vec::new();
        if let Some(Meta::Value(Value::Object(id))) = self.at(pos).and_then(|s| vm.world.meta_of(s)) {
            if things.contains(id) {
                found.push(Reading { end: pos + 1, level: PRIMARY, score: Score { scoped: 1, ..Score::literal(1) }, node: Rc::new(Node::Object(*id)), verb: pos });
            }
            return found;
        }
        let from = self.past_article(pos, &["the", "a", "an", "some", "my", "his", "her", "their", "its"]).unwrap_or(pos);
        for (end, words) in self.words(from).iter().cloned() {
            for &id in things.iter() {
                let object = &vm.world.objects[id as usize];
                let names: Vec<String> = std::iter::once(&object.name).chain(&object.aliases).map(|n| n.to_lowercase()).collect();
                let known = |word: &str| names.iter().any(|n| n.split_whitespace().any(|w| w == word));
                if !words.split(' ').all(known) {
                    continue;
                }
                // Without the spaces, as they aren't counted in a pattern
                let letters = words.chars().filter(|c| *c != ' ').count() as u32;
                let score = Score { literal: letters, scoped: 1, exact: names.contains(&words) as u32, patterns: 1, ..Score::default() };
                add(&mut found, pos, Reading { end, level: PRIMARY, score, node: Rc::new(Node::Object(id)), verb: pos });
            }
        }
        if vm.world.groups.contains_key("pronoun") {
            for reading in self.group(vm, pos, &"pronoun".into(), locals).iter() {
                // One that could be several is the first of them that is here
                let meant = match vm.look(&reading.node) {
                    Ok(Value::Object(id)) => things.contains(&id).then_some(id),
                    Ok(Value::List(items)) => items.iter().find_map(|item| match item {
                        Value::Object(id) if things.contains(id) => Some(*id),
                        _ => None,
                    }),
                    Ok(_) => None,
                    Err(signal) => {
                        self.fault = Some(signal);
                        None
                    }
                };
                if let Some(id) = meant {
                    add(&mut found, pos, Reading { node: Rc::new(Node::Object(id)), score: reading.score.plus(Score { scoped: 1, ..Score::default() }), ..reading.clone() });
                }
            }
        }
        found
    }
}

/// The best of some readings, as one.
pub fn best(start: usize, readings: &[Reading]) -> Option<Reading> {
    let mut readings = readings.iter();
    let mut best = readings.next()?.clone();
    for reading in readings {
        match reading.score.rank().cmp(&best.score.rank()) {
            std::cmp::Ordering::Greater => best = reading.clone(),
            std::cmp::Ordering::Less => {}
            std::cmp::Ordering::Equal => best.node = either(start, reading.end, &best.node, &reading.node),
        }
    }
    Some(best)
}

/// Whether any pattern of a group could begin with this symbol.
fn could_start(vm: &Vm, group: &str, sym: Sym) -> bool {
    let Some(defs) = vm.world.groups.get(group) else { return false };
    defs.iter().any(|i| match vm.world.defs[*i].elems.first() {
        Some(Elem::Literal(text)) => text[0] == lower(sym),
        Some(Elem::Meta(meta)) => *meta == sym,
        Some(Elem::Hole { kind: Kind::Group { group: inner, .. }, .. }) if **inner != *group => could_start(vm, inner, sym),
        _ => true,
    })
}

/// A name as it is looked up: lower case, one space between words, and no
/// article.
pub fn plain_name(text: &str) -> String {
    let lowered = text.to_lowercase();
    let mut words: Vec<&str> = lowered.split_whitespace().collect();
    if words.len() > 1 && ARTICLES.contains(&words[0]) {
        words.remove(0);
    }
    words.join(" ")
}

/// How the locals say that one of them was made by `let`: by having this as
/// well, which no words can be.
fn changeable(name: &str) -> Name {
    format!("={name}").into()
}

/// The name a statement makes for the rest of its block.
fn made_local(vm: &Vm, node: &Node) -> Option<Name> {
    // However it's read, the name is made. What could mean several things is
    // the mistake to tell, and not that the next line can't use it
    if let Node::Choice { options, .. } = node {
        let made = made_local(vm, options.first()?)?;
        return options.iter().all(|option| made_local(vm, option) == Some(made)).then_some(made);
    }
    let Node::Call { def, args } = node else { return None };
    let hole = vm.world.defs[*def].elems.iter().find_map(|e| match e {
        Elem::Hole { name, kind: Kind::Local } => Some(name),
        _ => None,
    })?;
    match args.iter().find(|(name, _)| name == hole) {
        Some((_, Arg::Run(node))) => match &**node {
            Node::Literal(Value::Text(text)) => Some(plain_name(text).into()),
            _ => None,
        },
        _ => None,
    }
}

/// The names some matched code gives to things.
fn called(vm: &Vm, node: &Node, names: &mut Vec<Name>) {
    match node {
        Node::Call { def, args } => {
            for (name, arg) in args {
                let (Arg::Run(node) | Arg::Unrun(node)) = arg;
                let kind = vm.world.defs[*def].elems.iter().find_map(|e| match e {
                    Elem::Hole { name: n, kind } if n == name => Some(kind),
                    _ => None,
                });
                match (kind, &**node) {
                    (Some(Kind::Group { private: true, .. }), _) => {}
                    (Some(Kind::Naming), Node::Literal(Value::Text(text))) => {
                        let name: Name = plain_name(text).into();
                        if !names.contains(&name) {
                            names.push(name);
                        }
                    }
                    _ => called(vm, node, names),
                }
            }
        }
        Node::Named(_, inner) | Node::Deferred(_, inner) | Node::Line(_, inner) => called(vm, inner, names),
        _ => {}
    }
}

/// Matched code with something done to each piece directly inside it.
pub fn rebuilt<E>(node: &Rc<Node>, each: &mut dyn FnMut(&Rc<Node>) -> Result<Rc<Node>, E>) -> Result<Rc<Node>, E> {
    Ok(Rc::new(match &**node {
        Node::Call { def, args } => {
            let mut new = Vec::with_capacity(args.len());
            for (name, arg) in args {
                new.push((name.clone(), match arg {
                    Arg::Run(node) => Arg::Run(each(node)?),
                    Arg::Unrun(node) => Arg::Unrun(each(node)?),
                }));
            }
            Node::Call { def: *def, args: new }
        }
        Node::Host { name, args } => Node::Host { name: *name, args: args.iter().map(each).collect::<Result<_, E>>()? },
        Node::Block(nodes) => Node::Block(nodes.iter().map(each).collect::<Result<_, E>>()?),
        Node::List(nodes) => Node::List(nodes.iter().map(each).collect::<Result<_, E>>()?),
        Node::Named(names, inner) => Node::Named(names.clone(), each(inner)?),
        Node::Deferred(names, inner) => Node::Deferred(names.clone(), each(inner)?),
        Node::Let(name, inner) => Node::Let(name.clone(), each(inner)?),
        Node::Line(line, inner) => Node::Line(*line, each(inner)?),
        Node::Packed(inner) => Node::Packed(each(inner)?),
        _ => return Ok(node.clone()),
    }))
}

/// Matched code with the places of any choices in it corrected.
fn moved(node: &Rc<Node>, back: &dyn Fn(usize) -> usize) -> Rc<Node> {
    if let Node::Choice { start, end, options } = &**node {
        return Rc::new(Node::Choice { start: back(*start), end: back(*end), options: options.clone() });
    }
    let done: Result<_, std::convert::Infallible> = rebuilt(node, &mut |n| Ok(moved(n, back)));
    done.unwrap_or_else(|never| match never {})
}

/// The name of a hole that some code depends on, if it does.
pub fn free_hole(node: &Node) -> Option<&Name> {
    match node {
        Node::Local(name) | Node::Packet(name) | Node::Place(name) => Some(name),
        Node::Call { args, .. } => args.iter().find_map(|(_, Arg::Run(node) | Arg::Unrun(node))| free_hole(node)),
        Node::Host { args, .. } | Node::Block(args) | Node::List(args) => args.iter().find_map(|n| free_hole(n)),
        Node::Named(_, inner) | Node::Deferred(_, inner) | Node::Let(_, inner) | Node::Line(_, inner) | Node::Packed(inner) => free_hole(inner),
        _ => None,
    }
}

/// Each definition some code calls, once.
pub fn calls(node: &Node, found: &mut Vec<usize>) {
    match node {
        Node::Literal(value) => value_calls(value, found),
        Node::Call { def, args } => {
            if !found.contains(def) {
                found.push(*def);
            }
            args.iter().for_each(|(_, Arg::Run(node) | Arg::Unrun(node))| calls(node, found));
        }
        Node::Host { args: nodes, .. } | Node::Block(nodes) | Node::List(nodes) => nodes.iter().for_each(|n| calls(n, found)),
        Node::Named(_, inner) | Node::Deferred(_, inner) | Node::Let(_, inner) | Node::Line(_, inner) => calls(inner, found),
        Node::Packed(inner) | Node::Again(inner) | Node::Later(inner) | Node::Once(inner) => calls(inner, found),
        _ => {}
    }
}

fn value_calls(value: &Value, found: &mut Vec<usize>) {
    match value {
        Value::Code(code) => calls(&code.read(None), found),
        Value::Quote { parts: items, .. } | Value::List(items) => items.iter().for_each(|v| value_calls(v, found)),
        _ => {}
    }
}

/// The newest pattern used in some matched code, by number.
fn newest(node: &Node) -> Option<usize> {
    match node {
        Node::Call { def, args } => args.iter().filter_map(|(_, Arg::Run(node) | Arg::Unrun(node))| newest(node)).max().max(Some(*def)),
        Node::Host { args, .. } | Node::Block(args) | Node::List(args) => args.iter().filter_map(|n| newest(n)).max(),
        Node::Choice { options, .. } => options.iter().filter_map(|n| newest(n)).max(),
        Node::Named(_, inner) | Node::Deferred(_, inner) | Node::Let(_, inner) | Node::Line(_, inner) | Node::Packed(inner) => newest(inner),
        _ => None,
    }
}

/// A line of play with the choices between patterns made: whichever uses the
/// newest, so that a story's own goes before the library's. That leaves the
/// choices between objects, which are the player's to make, and any in
/// ordinary code, where a guess could hide a mistake.
pub fn settled(world: &World, node: &Rc<Node>) -> Rc<Node> {
    if let Node::Choice { start, end, options } = &**node {
        let is_command = |option: &Rc<Node>| matches!(&**option, Node::Call { def, .. } if &*world.defs[*def].group != "phrase");
        if !options.iter().all(is_command) {
            return node.clone();
        }
        let most = options.iter().filter_map(|option| newest(option)).max();
        let mut left: Vec<Rc<Node>> = options.iter().filter(|option| newest(option) == most).cloned().collect();
        return if left.len() == 1 {
            settled(world, &left.remove(0))
        } else {
            Rc::new(Node::Choice { start: *start, end: *end, options: left })
        };
    }
    if find_choice(node).is_none() {
        return node.clone();
    }
    let done: Result<_, std::convert::Infallible> = rebuilt(node, &mut |n| Ok(settled(world, n)));
    done.unwrap_or_else(|never| match never {})
}

/// The first undecided choice in some matched code.
pub fn find_choice(node: &Node) -> Option<&Node> {
    match node {
        Node::Choice { .. } => Some(node),
        Node::Call { args, .. } => args.iter().find_map(|(_, arg)| match arg {
            Arg::Run(node) | Arg::Unrun(node) => find_choice(node),
        }),
        Node::Host { args, .. } | Node::Block(args) | Node::List(args) => args.iter().find_map(|n| find_choice(n)),
        Node::Named(_, inner) | Node::Deferred(_, inner) | Node::Let(_, inner) | Node::Line(_, inner) | Node::Packed(inner) => find_choice(inner),
        _ => None,
    }
}
