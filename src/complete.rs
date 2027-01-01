//! What could be written at a place in a source, for an editor. Two things
//! know about that, and neither could do it alone:
//!
//! * The group `autocomplete` says what there is. Once a story has been read,
//!   every statement of it and of its library is matched with that group, as
//!   it was with `declaration` before, and its patterns offer names with
//!   `@autocomplete-offer`.
//! * The matcher says what fits. What is before the place is matched, and
//!   whatever patterns were waiting for more when it ran out are what could
//!   go on from there. Their words can be written too.
//!
//! A source that is being written seldom compiles, so the statement around
//! the place is left out while the rest is read, and mistakes in that are
//! passed over.

use crate::english::{gerund, singular_verb};
use crate::matcher::{best, calls, plain_name, Matcher, Stop, ARTICLES};
use crate::pattern::{char_of, holes, is_blank, is_word, lower};
use crate::source::LIBRARY;
use crate::vm::{Mode, Vm};
use crate::world::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// How reasonable something is if nobody says, out of 100.
const USUAL: i64 = 50;
/// How many words before the one being typed could be part of the same name.
const MOST_BEFORE: usize = 4;

/// A file of the game as it is in the editor, saved or not.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Unsaved {
    pub name: String,
    /// Where it is kept, if it has been.
    pub path: Option<PathBuf>,
    pub text: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Asked {
    /// The story's own file first.
    pub files: Vec<Unsaved>,
    /// The folder names are looked for in.
    pub folder: Option<PathBuf>,
    /// Which file the place is in, and where, as UTF-16 has it.
    pub current: usize,
    pub at: usize,
    /// Only say what is at the place already.
    #[serde(default)]
    pub explain: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Item {
    pub name: String,
    /// What it is, such as "room, in cave.cai".
    pub about: String,
    /// What the comment about it says.
    pub comment: Option<String>,
    /// How reasonable it is, out of 100, and whether it could go here at all.
    pub score: i64,
    pub fits: bool,
    /// How much of it is before the word at the place, as UTF-16 has it.
    pub back: usize,
}

/// A name that `@autocomplete-offer` was given.
#[derive(Debug, Clone)]
pub struct Offer {
    pub name: String,
    /// What it is, or code to say that and how reasonable it is.
    pub about: Option<Value>,
    from: (Rc<str>, usize),
}

/// What is offered while a story is gone through, and where that is.
#[derive(Default)]
pub struct Offers {
    found: Vec<Offer>,
    at: (Rc<str>, usize),
}

impl Offers {
    pub fn add(&mut self, name: &str, about: Option<Value>) {
        let mut words: Vec<&str> = name.split_whitespace().collect();
        if words.len() > 1 && ARTICLES.contains(&&*words[0].to_lowercase()) {
            words.remove(0);
        }
        if !words.is_empty() {
            self.found.push(Offer { name: words.join(" "), about, from: self.at.clone() });
        }
    }
}

/// A file that has been read: its name, and its text as it was written.
pub(crate) type Read = (Rc<str>, Rc<str>);

/// Files by where they are, whatever the case or the slashes.
pub(crate) fn place(path: &Path) -> String {
    path.to_string_lossy().to_lowercase().replace('/', "\\")
}

/// The comment about what is on a line: what is directly above it, or else
/// what is after it.
fn comment(text: &str, line: usize) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    let line = line.checked_sub(1)?;
    let is_comment = |l: &&&str| l.trim_start().starts_with("//");
    let mut above: Vec<&str> = lines.get(..line)?.iter().rev().take_while(is_comment).map(|l| l.trim().trim_start_matches('/').trim()).collect();
    above.reverse();
    let mut paragraphs = vec![String::new()];
    for words in above {
        match paragraphs.last_mut() {
            _ if words.is_empty() => paragraphs.push(String::new()),
            Some(last) if !last.is_empty() => *last += &format!(" {words}"),
            Some(last) => last.push_str(words),
            None => {}
        }
    }
    paragraphs.retain(|p| !p.is_empty());
    if paragraphs.is_empty() {
        let after = lines.get(line)?.rsplit_once(" // ")?.1.trim();
        return (!after.contains('"') && !after.is_empty()).then(|| after.into());
    }
    Some(paragraphs.join("\n"))
}

/// The words of a pattern from one of its elements to its next hole.
fn words_from(elems: &[Elem], which: usize) -> Vec<String> {
    let shown = |text: &[Sym]| text.iter().filter_map(|c| char_of(*c)).collect::<String>();
    let begins = match &elems[which] {
        Elem::Literal(text) => vec![shown(text)],
        Elem::Either(choices) => choices.iter().map(|text| shown(text)).collect(),
        _ => return Vec::new(),
    };
    let mut rest = String::new();
    for elem in &elems[which + 1..] {
        match elem {
            Elem::Literal(text) => rest += &shown(text),
            Elem::Space => rest.push(' '),
            _ => break,
        }
    }
    // Punctuation is quicker to type than to choose
    let is_worth = |text: &String| text.starts_with(char::is_alphabetic);
    begins.into_iter().filter(is_worth).map(|first| format!("{first}{rest}").trim_end().to_string()).collect()
}

/// How many words of a pattern are straight before one of its elements, with
/// no hole between: the "play" of "play sound".
fn words_before(elems: &[Elem], which: usize) -> usize {
    let straight = elems[..which].iter().rev().take_while(|e| matches!(e, Elem::Literal(_) | Elem::Either(_) | Elem::Space));
    straight.filter(|e| !matches!(e, Elem::Space)).count()
}

/// The last words of a line, if they are enough to know a name by. An
/// article before them is no part of it.
fn last_words(line: &str, count: usize) -> &str {
    let starts: Vec<usize> = line.char_indices().filter(|(at, c)| !c.is_whitespace() && !line[..*at].ends_with(|c: char| !c.is_whitespace())).map(|(at, _)| at).collect();
    let mut starts = starts[starts.len().saturating_sub(count)..].iter();
    let is_article = |at: &&usize| ARTICLES.iter().any(|article| line[**at..].split_whitespace().next().is_some_and(|word| is_same(word, article)));
    let words = starts.find(|at| !is_article(at)).map_or("", |at| &line[*at..]);
    if words.trim_end().chars().count() >= 3 && words.ends_with(' ') { words } else { "" }
}

/// What kinds of name could go at a place, by what was waiting there.
#[derive(Default)]
struct Fitting {
    any: bool,
    variable: bool,
    property: bool,
    adjective: bool,
    class: bool,
    action: bool,
    /// The same as the player would type it, as in "trying to take", and as
    /// it is with she: "the guard takes".
    bare: bool,
    third: bool,
    object: bool,
    /// How tightly a word that begins a pattern has to bind, for each hole
    /// it could be in, or nothing if it could be a whole statement.
    bindings: Vec<Option<Binding>>,
}

/// What was waiting for more where a source ran out.
struct Waiting {
    stops: Vec<Stop>,
    fitting: Fitting,
    locals: Vec<Name>,
}

/// A story that has been read, kept for the next thing typed in the same
/// statement.
struct Known {
    files: Vec<Unsaved>,
    folder: Option<PathBuf>,
    vm: Vm,
    offers: Vec<Offer>,
    texts: HashMap<Rc<str>, Rc<str>>,
    /// Every word in them, for telling which verb "taking" is of.
    words: HashSet<String>,
}

#[derive(Default)]
pub struct Completer {
    known: Option<Known>,
}

/// The statement around a place, as bytes of the text.
fn statement(vm: &mut Vm, text: &str, at: usize) -> (usize, usize) {
    let input = Rc::new(vm.read_source(text));
    // A metacharacter is one symbol there
    let place = vm.read_source(&text[..at]).len();
    let mut matcher = Matcher::new(input.clone(), Vec::new());
    let mut to = 0;
    let (from, to) = loop {
        let start = matcher.skip_lines(vm, to);
        if start > place || start >= input.len() {
            // It is between two
            return (at, at);
        }
        to = matcher.statement_end(vm, start, None).max(start + 1);
        if to >= place {
            break (start, to);
        }
        // With no brace to close it yet, a block ends where its first line
        // does. What is indented after that is still likely to be in it
        let is_open = input[start..to].iter().rev().find(|c| !is_blank(**c)) == Some(&('{' as Sym));
        let at_margin = |p: usize| input[p] == '\n' as Sym && input.get(p + 1).is_some_and(|c| is_word(*c));
        if is_open && !(to..place).any(at_margin) {
            break (start, place);
        }
    };
    // Both as they are in the text
    let line = |pos: usize| input[..pos].iter().filter(|c| **c == '\n' as Sym).count();
    let starts: Vec<usize> = std::iter::once(0).chain(text.match_indices('\n').map(|(at, _)| at + 1)).collect();
    let begin = starts[line(from)];
    let begin = begin + text[begin..at.max(begin)].len() - text[begin..at.max(begin)].trim_start().len();
    let mut end = starts.get(line(to.min(input.len())) + 1).map_or(text.len(), |next| next - 1);
    // A quote or a brace that isn't closed yet takes in all that is after it,
    // but what is at the margin is likely to be something else
    let after = text[at..].find('\n').map_or(text.len(), |next| at + next + 1);
    let mut next = after;
    while next < end {
        if text[next..].starts_with(char::is_alphanumeric) && !["else", "elif"].iter().any(|word| text[next..].starts_with(word)) {
            end = next - 1;
            break;
        }
        next = text[next..].find('\n').map_or(text.len(), |more| next + more + 1);
    }
    (begin.min(at), end.max(at))
}

/// Where the word at a place starts.
fn word_start(text: &str, at: usize) -> usize {
    let is_part = |c: char| is_word(c as Sym) || c == '-';
    let from = text[..at].trim_end_matches(is_part).len();
    // A minus isn't part of what is after it
    from + text[from..at].len() - text[from..at].trim_start_matches('-').len()
}

fn utf16_to_byte(text: &str, at: usize) -> usize {
    let mut units = 0;
    for (byte, c) in text.char_indices() {
        if units >= at {
            return byte;
        }
        units += c.len_utf16();
    }
    text.len()
}

/// Whether two are the same but for their case.
fn is_same(a: &str, b: &str) -> bool {
    a.chars().flat_map(char::to_lowercase).eq(b.chars().flat_map(char::to_lowercase))
}

/// How much of the text before a word is the start of a name that the word
/// could go on with: the "red " of "red pen".
fn before(name: &str, line: &str) -> Option<usize> {
    let starts = name.match_indices(' ').map(|(at, _)| at + 1).take(MOST_BEFORE).collect::<Vec<_>>();
    starts.into_iter().rev().find(|length| {
        let Some(from) = line.len().checked_sub(*length).filter(|from| line.is_char_boundary(*from)) else { return false };
        is_same(&line[from..], &name[..*length]) && !line[..from].ends_with(|c: char| is_word(c as Sym))
    })
}

impl Completer {
    /// What could be written at a place, the best first, or what is there.
    pub fn complete(&mut self, asked: &Asked) -> Vec<Item> {
        let Some(file) = asked.files.get(asked.current) else { return Vec::new() };
        let text = file.text.replace("\r\n", "\n");
        // Every line is a unit shorter than the editor has it if it counted
        // both parts of its ends
        let at = if text.len() == file.text.len() { utf16_to_byte(&text, asked.at) } else {
            file.text[..utf16_to_byte(&file.text, asked.at)].replace("\r\n", "\n").len()
        };
        let at = if asked.explain { at + text[at..].len() - text[at..].trim_start_matches(|c: char| is_word(c as Sym)).len() } else { at };
        // What a line is divided up by is the library's to say
        let mut vm = match self.known.take() {
            Some(known) if known.folder == asked.folder => known,
            _ => self.read(asked, &asked.files),
        };
        let (from, to) = statement(&mut vm.vm, &text, at);
        let mut files = asked.files.clone();
        files[asked.current].text = if asked.explain { text.clone() } else {
            // As many lines as there were
            let blank: String = text[from..to].chars().filter(|c| *c == '\n').collect();
            [&text[..from], &blank, &text[to..]].concat()
        };
        if vm.files != files {
            vm = self.read(asked, &files);
        }
        let world = vm.vm.world.clone();
        let items = vm.items(&file.name, &text, (from, to), at, asked.explain);
        vm.vm.replace_world(world);
        vm.vm.discard_output();
        self.known = Some(vm);
        items
    }

    /// Read a story, and everything in it that has something to offer.
    fn read(&self, asked: &Asked, files: &[Unsaved]) -> Known {
        let mut vm = Vm::default();
        vm.dir = asked.folder.clone().unwrap_or_default();
        vm.quiet = true;
        vm.read = Some(Vec::new());
        vm.unsaved = files.iter().map(|file| (place(&file.path.clone().unwrap_or_else(|| vm.dir.join(&file.name))), file.text.clone())).collect();
        // Its mistakes are for when it is compiled
        if let Some(main) = files.first() {
            vm.read_text(&main.text, &main.name);
        }
        let mut texts = vm.read.take().unwrap_or_default();
        // An image has nothing of what it was made from
        let used: HashSet<Name> = vm.world.defs.iter().map(|def| def.file).collect();
        let is_new = |texts: &[Read], name: &str| !texts.iter().any(|(known, _)| **known == *name);
        for name in used {
            if is_new(&texts, &name) {
                let text = LIBRARY.iter().find(|(known, _)| *known == &*name).map(|(_, text)| text.to_string());
                if let Some(text) = text.or_else(|| std::fs::read_to_string(vm.dir.join(&*name)).ok()) {
                    texts.push(((*name).into(), text.replace("\r\n", "\n").into()));
                }
            }
        }
        // What a library says of its own names goes before what a story's
        // use of them looks like
        let order = |name: &str| LIBRARY.iter().position(|(known, _)| *known == name).unwrap_or(usize::MAX);
        texts.sort_by(|a, b| (order(&a.0), &a.0).cmp(&(order(&b.0), &b.0)));
        let offers = vm.offers_in(&texts);
        vm.errors.clear();
        vm.discard_output();
        let words = texts.iter().flat_map(|(_, text)| text.split(|c: char| !c.is_alphabetic())).filter(|word| !word.is_empty()).map(str::to_lowercase).collect();
        Known { files: files.to_vec(), folder: asked.folder.clone(), vm, offers, texts: texts.into_iter().collect(), words }
    }
}

impl Vm {
    /// Match every statement of some files with the group `autocomplete`.
    fn offers_in(&mut self, texts: &[Read]) -> Vec<Offer> {
        let group: Name = "autocomplete".into();
        if !self.world.groups.contains_key(&group) {
            return Vec::new();
        }
        let world = self.world.clone();
        self.offers = Some(Offers::default());
        for (file, text) in texts {
            let mut input = self.read_source(text);
            input.push('\n' as Sym);
            let input = Rc::new(input);
            let breaks: Vec<usize> = (0..input.len()).filter(|p| input[*p] == '\n' as Sym).collect();
            let mut pos = 0;
            loop {
                let mut matcher = Matcher::new(input.clone(), Vec::new());
                pos = matcher.skip_lines(self, pos);
                if pos >= input.len() {
                    break;
                }
                let end = matcher.statement_end(self, pos, None).max(pos + 1);
                matcher.within(pos, end);
                matcher.pass = group;
                let found = matcher.group(self, pos, &group, 0);
                let whole: Vec<_> = found.iter().filter(|r| matcher.ends_line(self, r.end)).cloned().collect();
                if let Some(reading) = best(pos, &whole) {
                    let node = match &*reading.node {
                        Node::Choice { options, .. } => options[0].clone(),
                        _ => reading.node.clone(),
                    };
                    if let Some(offers) = &mut self.offers {
                        offers.at = (file.clone(), 1 + breaks.partition_point(|b| *b < pos));
                    }
                    // One that goes wrong offers what it had by then
                    let _ = self.eval(&node, Mode::Evaluate);
                }
                pos = end;
            }
        }
        self.replace_world(world);
        let mut seen = HashSet::new();
        let found = self.offers.take().map(|offers| offers.found).unwrap_or_default();
        found.into_iter().filter(|offer| seen.insert(plain_name(&offer.name))).collect()
    }
}

impl Known {
    fn items(&mut self, file: &str, text: &str, (from, to): (usize, usize), at: usize, explain: bool) -> Vec<Item> {
        let start = word_start(text, at);
        let line_start = text[..start].rfind('\n').map_or(0, |p| p + 1).max(from.min(start));
        let line = text[line_start..start].to_string();
        let common = {
            let mut common: HashMap<String, i64> = HashMap::new();
            for word in text.split(|c: char| !is_word(c as Sym)).filter(|word| !word.is_empty()) {
                *common.entry(word.to_lowercase()).or_default() += 1;
            }
            common
        };
        // What is there already, when that is all that is asked about
        let is_there = |name: &str, back: usize| {
            let rest = &text[start - back..];
            let end = name.chars().count();
            let there: String = rest.chars().take(end).collect();
            is_same(&there, name) && back + (at - start).min(1) <= name.len() && !rest.chars().nth(end).is_some_and(|c| is_word(c as Sym))
        };

        let mut items: Vec<(Item, usize)> = Vec::new();
        self.declare(&text[from.min(start)..start]);
        let mut waiting: HashMap<usize, Waiting> = HashMap::new();
        waiting.insert(0, self.waiting(&text[from.min(start)..start]));

        for offer in self.offers.clone() {
            let back = before(&offer.name, &line).unwrap_or(0);
            if explain && !is_there(&offer.name, back) {
                continue;
            }
            if !waiting.contains_key(&back) {
                let found = self.waiting(&text[from.min(start - back)..start - back]);
                waiting.insert(back, found);
            }
            let fits = self.fits(&waiting[&back].fitting, &offer.name);
            // Being half written already is better than any reason not to be
            let Some((score, about)) = self.about(&offer, &line[..line.len() - back]) else { continue };
            let score = if back > 0 { 100 } else { score };
            let about = self.said_of(about, &offer.from.0, file);
            let comment = self.texts.get(&offer.from.0).and_then(|text| comment(text, offer.from.1));
            let back = text[start - back..start].encode_utf16().count();
            let is_action = self.vm.world.verbs.contains_key(&plain_name(&offer.name));
            let fitting = &waiting[&0].fitting;
            if back == 0 && is_action && !explain && (fitting.bare || fitting.third) {
                let bare = self.bare(&offer.name);
                let forms = [(fitting.bare, bare.clone()), (fitting.third, singular_verb(&bare))];
                for (_, name) in forms.into_iter().filter(|(fits, name)| *fits && bare != offer.name && *name != offer.name) {
                    items.push((Item { name, about: about.clone(), comment: comment.clone(), score, fits: true, back }, 0));
                }
            }
            items.push((Item { name: offer.name.clone(), about, comment, score, fits, back }, offer.name.len()));
        }

        let here = &waiting[&0];
        for local in &here.locals {
            if local.starts_with(char::is_alphabetic) && (!explain || is_there(local, 0)) {
                items.retain(|(item, _)| !is_same(&item.name, local));
                items.push((Item { name: local.to_string(), about: "local".into(), comment: None, score: 90, fits: here.fitting.any, back: 0 }, local.len()));
            }
        }

        // The words of patterns. Several can go on with the same ones
        let used = if explain { self.used(&text[from..to]) } else { Vec::new() };
        let mut words: Vec<((String, usize), Vec<Stop>)> = Vec::new();
        for stop in &here.stops {
            let elems = &self.vm.world.defs[stop.def].elems;
            let begun = last_words(&line, words_before(elems, stop.elem));
            for rest in words_from(elems, stop.elem) {
                let text = (format!("{begun}{rest}"), begun.len());
                if ARTICLES.contains(&&*rest) || (explain && !is_there(&text.0, text.1)) {
                    continue;
                }
                match words.iter_mut().find(|(known, _)| *known == text) {
                    Some((_, stops)) if stops.iter().any(|known| known.def == stop.def) => {}
                    Some((_, stops)) => stops.push(stop.clone()),
                    None => words.push((text, vec![stop.clone()])),
                }
            }
        }
        for ((name, back), mut stops) in words {
            let fits = |stop: &Stop| {
                let level = self.vm.world.defs[stop.def].level;
                stop.elem > 0 || here.fitting.bindings.iter().any(|binding| binding.is_none_or(|binding| level < STATEMENT && binding.fits(level)))
            };
            stops.sort_by_key(|stop| (!used.contains(&stop.def), !fits(stop), std::cmp::Reverse(stop.elem), stop.def));
            let (stop, others) = (&stops[0], stops.len() - 1);
            let def = &self.vm.world.defs[stop.def];
            let more = if others == 0 { String::new() } else { format!(", and {others} more") };
            let about = self.said_of(format!("{}{more}", def.head), &def.file, file);
            let often = name[back..].split(' ').map(|word| common.get(word).copied().unwrap_or(0)).min().unwrap_or(0).min(40);
            let goes_on = def.elems[..stop.elem].iter().any(|e| matches!(e, Elem::Literal(text) if !ARTICLES.iter().any(|article| chars(article) == *text)));
            let opens = stop.elem == 0 && here.fitting.bindings.contains(&None);
            let score = if used.contains(&stop.def) { 100 } else { often + if opens || goes_on { 60 } else { 30 } };
            let comment = self.texts.get(&*def.file).and_then(|text| comment(text, def.line));
            let length = name.len();
            let back = name[..back].encode_utf16().count();
            items.push((Item { fits: fits(stop), name, about, comment, score, back }, length));
        }
        if explain {
            // All of "carried by", and not just the "carried"
            items.sort_by_key(|(item, length)| (std::cmp::Reverse(*length), !item.fits, std::cmp::Reverse(item.score)));
            items.truncate(1);
        } else {
            // The story's own before the library's
            items.sort_by_cached_key(|(item, _)| (!item.fits, -item.score, item.about.contains(", in "), item.name.to_lowercase()));
        }
        items.into_iter().map(|(item, _)| item).collect()
    }

    /// The verb that an action's name is a form of. That is a guess, and the
    /// source is likely to have the right one in it somewhere.
    fn bare(&self, action: &str) -> String {
        let (first, rest) = action.split_once(' ').map_or((action, String::new()), |(first, rest)| (first, format!(" {rest}")));
        let Some(stem) = first.strip_suffix("ing") else { return action.into() };
        let mut could = vec![stem.to_string(), format!("{stem}e")];
        could.extend(stem.char_indices().last().map(|(last, _)| stem[..last].to_string()));
        could.retain(|verb| gerund(verb) == first);
        let known = could.iter().find(|verb| self.words.contains(&verb.to_lowercase())).or(could.first());
        known.map_or_else(|| action.into(), |verb| verb.clone() + &rest)
    }

    fn said_of(&self, about: String, from: &str, file: &str) -> String {
        if from == file || from.is_empty() { about } else { format!("{about}, in {from}") }
    }

    /// How reasonable an offer is after the line so far, and what it is.
    /// Nothing if it is never to be said here.
    fn about(&mut self, offer: &Offer, line: &str) -> Option<(i64, String)> {
        let entity = self.vm.world.named(&plain_name(&offer.name)).or_else(|| self.vm.world.names.get(&plain_name(&offer.name)).copied());
        let usual = match entity {
            Some(Entity::Object(_)) => "object",
            Some(Entity::Property(_)) => "property",
            Some(Entity::Variable(_)) => "variable",
            None => "name",
        };
        let usual = || Some((USUAL, usual.to_string()));
        let Some(about) = &offer.about else { return usual() };
        let it = match entity {
            Some(Entity::Object(id)) => Value::Object(id),
            Some(Entity::Property(id)) => Value::Property(id),
            Some(Entity::Variable(id)) => Value::Variable(id),
            None => Value::Nothing,
        };
        let typed = std::mem::replace(&mut self.vm.typed, line.trim().into());
        // So that it can't change anything
        self.vm.matching += 1;
        let said = match about {
            Value::Code(_) => self.vm.run_about(it, about.clone(), Mode::Evaluate),
            about => Ok(about.clone()),
        };
        let found = said.and_then(|said| match &said {
            Value::List(items) => {
                let score = if let Some(Value::Number(score)) = items.front() { (*score).clamp(0, 100) } else { USUAL };
                let about = items.get(1).map_or(Ok(String::new()), |about| self.vm.render(about))?;
                Ok((score, about))
            }
            said => Ok((USUAL, self.vm.render(said)?)),
        });
        self.vm.matching -= 1;
        self.vm.typed = typed;
        self.vm.discard_output();
        match found {
            Ok((0, _)) => None,
            Ok((score, about)) if about.is_empty() => usual().map(|(_, usual)| (score, usual)),
            Ok(found) => Some(found),
            Err(_) => usual(),
        }
    }

    /// Declare what the statement being written would, so that the rest of
    /// it can be read: the lamp of "The lamp is a ".
    fn declare(&mut self, written: &str) {
        if written.trim().is_empty() {
            return;
        }
        let vm = &mut self.vm;
        let mut input = vm.read_source(written);
        // Something has to be there for it to be a declaration
        input.extend(chars("x\n"));
        let input = Rc::new(input);
        let mut matcher = Matcher::new(input.clone(), Vec::new());
        if matcher.skip_lines(vm, 0) != 0 || vm.written(&mut matcher, 0).is_some() {
            return;
        }
        matcher.within(0, input.len());
        let found = matcher.group(vm, 0, &"declaration".into(), 0);
        let Some(reading) = best(0, &found) else { return };
        let node = if let Node::Choice { options, .. } = &*reading.node { options[0].clone() } else { reading.node.clone() };
        let _ = vm.eval(&node, Mode::Evaluate);
        for name in std::mem::take(&mut vm.perhaps) {
            let declare = Node::Host { name: crate::host::HostCall::DeclareVariable, args: vec![Rc::new(Node::Literal(Value::Text(name.as_str().into()))), Rc::new(Node::Literal(Value::Nothing))] };
            let _ = vm.eval(&declare, Mode::Evaluate);
        }
        vm.errors.clear();
    }

    /// Match a statement as far as it goes, and see what wants more.
    fn waiting(&mut self, written: &str) -> Waiting {
        let mut input = self.vm.read_source(written);
        let is_article = |input: &[Sym]| {
            let end = input.iter().rposition(|c| !is_blank(*c)).map_or(0, |p| p + 1);
            let from = input[..end].iter().rposition(|c| !is_word(*c)).map_or(0, |p| p + 1);
            let word: String = input[from..end].iter().filter_map(|c| char_of(lower(*c))).collect();
            (end < input.len() && ARTICLES.contains(&&*word)).then_some(from)
        };
        let mut stops = self.stops(&input);
        // A name is read past its article all at once, so nothing waits
        // there. Patterns that have one of their own do
        let mut names = None;
        if let Some(from) = is_article(&input) {
            input.truncate(from);
            let before = self.stops(&input);
            names = Some(before.clone());
            stops.0.retain(|stop| stop.elem > 0);
        }
        let (named, locals) = names.as_ref().unwrap_or(&stops).clone();
        let mut fitting = self.fitting(&named);
        if names.is_some() {
            fitting.bindings.clear();
            fitting.property = false;
            fitting.adjective = false;
        }
        Waiting { stops: stops.0, fitting, locals }
    }

    fn stops(&mut self, input: &[Sym]) -> (Vec<Stop>, Vec<Name>) {
        let vm = &mut self.vm;
        let input = Rc::new(input.to_vec());
        let mut matcher = Matcher::new(input.clone(), Vec::new());
        let (mut start, mut group, mut names) = (0, "phrase", Vec::new());
        match vm.written(&mut matcher, 0) {
            Some(Ok(written)) => {
                let Ok(elems) = crate::pattern::parse_pattern(&input[written.head.0..written.head.1], false, &vm.world.levels) else { return Default::default() };
                let (from, is_block) = match (written.body, written.test) {
                    (Some(body), _) => body,
                    (None, Some((_, (from, _)))) => (from, false),
                    _ => return Default::default(),
                };
                (start, group, names) = (from, if is_block { "tail" } else { "phrase" }, holes(&elems).copied().collect());
            }
            Some(Err(_)) => return Default::default(),
            None => {}
        }
        let mut matcher = Matcher::new(input.clone(), names.clone()).listing();
        start = matcher.skip_blank(vm, start);
        matcher.within(start, input.len());
        matcher.group(vm, start, &group.into(), 1);
        let stops = matcher.stops.take().unwrap_or_default();
        // Every local in force is in those of some hole
        for stop in &stops {
            for name in matcher.names_in_force(stop.locals) {
                if !names.contains(name) {
                    names.push(*name);
                }
            }
        }
        (stops, names)
    }

    fn fitting(&mut self, stops: &[Stop]) -> Fitting {
        let mut fitting = Fitting { any: !stops.is_empty(), ..Fitting::default() };
        for stop in stops {
            if stop.opens && !fitting.bindings.contains(&None) {
                fitting.bindings.push(None);
                fitting.object = true;
                fitting.variable = true;
            }
            let def = self.vm.world.defs[stop.def].clone();
            let Some(Elem::Hole { kind, .. }) = def.elems.get(stop.elem) else { continue };
            match kind {
                Kind::Variable => fitting.variable = true,
                Kind::Property => fitting.property = true,
                Kind::Quality => fitting.adjective = true,
                Kind::Class => fitting.class = true,
                Kind::Doing => fitting.action = true,
                Kind::Do => fitting.bare = true,
                Kind::Does => fitting.third = true,
                Kind::Group { group, .. } if self.vm.world.scopes.contains_key(group) => fitting.object = true,
                // Growing something that is there already isn't waiting
                Kind::Group { group, unrun, binding, question, .. } if &**group == "phrase" && (stop.elem > 0 || def.group != *group) => {
                    fitting.bindings.push(if *unrun && !*question && *binding == Binding::Any { None } else { Some(*binding) });
                    let hole = def.elems[..stop.elem].iter().filter(|e| matches!(e, Elem::Hole { .. })).count();
                    let takes = self.vm.def_takes(stop.def).holes.get(hole).copied().unwrap_or(crate::gives::Gives::ANYTHING);
                    fitting.variable = true;
                    fitting.object |= crate::gives::Gives::OBJECT.suits(takes);
                    // "The lamp is lit", though not "say lit"
                    fitting.adjective |= def.elems[..stop.elem].iter().any(|e| matches!(e, Elem::Literal(text) if *text == chars("is")));
                }
                _ => {}
            }
        }
        fitting
    }

    fn fits(&self, fitting: &Fitting, name: &str) -> bool {
        let world = &self.vm.world;
        let name = plain_name(name);
        match world.names.get(&name).copied().or_else(|| world.named(&name)) {
            Some(Entity::Variable(_)) => fitting.variable,
            Some(Entity::Property(id)) => fitting.property || (fitting.adjective && world.adjectives.contains(&id)),
            Some(Entity::Object(id)) => {
                fitting.object || (fitting.class && world.plurals.values().any(|class| *class == id)) || (fitting.action && world.verbs.values().any(|verb| *verb == id))
            }
            None => false,
        }
    }

    /// The patterns that a whole statement is read with, if it can be.
    fn used(&mut self, statement: &str) -> Vec<usize> {
        let vm = &mut self.vm;
        let mut used = Vec::new();
        let mut input = vm.read_source(statement);
        input.push('\n' as Sym);
        let input = Rc::new(input);
        let mut matcher = Matcher::new(input.clone(), Vec::new());
        let (mut start, mut group, mut names) = (0, "phrase", Vec::new());
        if let Some(Ok(written)) = vm.written(&mut matcher, 0) {
            let Some((from, is_block)) = written.body else { return used };
            let Ok(elems) = crate::pattern::parse_pattern(&input[written.head.0..written.head.1], false, &vm.world.levels) else { return used };
            (start, group, names) = (from, if is_block { "tail" } else { "phrase" }, holes(&elems).copied().collect());
        }
        let mut matcher = Matcher::new(input.clone(), names);
        start = matcher.skip_blank(vm, start);
        matcher.within(start, input.len());
        let found = matcher.group(vm, start, &group.into(), 1);
        let whole: Vec<_> = found.iter().filter(|r| matcher.ends_line(vm, r.end)).cloned().collect();
        if let Some(reading) = best(start, &whole) {
            calls(&reading.node, &mut used);
        }
        used
    }
}
