//! Reading source: turning a file into a stream, `def`, and the two
//! passes. The first pass takes in every definition and declared name, so
//! that ordinary patterns and names can be used before the line that makes
//! them. The second runs the statements in order. A definition that
//! changes how text is divided up (`whitespace`, `delimited`, `continuing`) counts from the next
//! line, since finding the lines depends on it.

use crate::heads::phrase;
use crate::host::HostCall;
use crate::library::hash_text;
use crate::matcher::*;
use crate::modes::{single, Checker};
use crate::pattern::*;
use crate::vm::{Mode, Outcome, Signal, Vm};
use crate::world::*;
use std::path::Path;
use std::rc::Rc;

/// `use` and comments, without which a story couldn't ask for the rest.
const BOOT: &str = include_str!("../stdlib/boot.cai");

/// The standard library, carried in the program.
pub const LIBRARY:&[(&str, &str)] = &[
    ("stdlib.cai", include_str!("../stdlib/stdlib.cai")),
    ("kernel.cai", include_str!("../stdlib/kernel.cai")),
    ("objects.cai", include_str!("../stdlib/objects.cai")),
    ("names.cai", include_str!("../stdlib/names.cai")),
    ("world.cai", include_str!("../stdlib/world.cai")),
    ("descriptions.cai", include_str!("../stdlib/descriptions.cai")),
    ("ministdlib.cai", include_str!("../stdlib/ministdlib.cai")),
    ("commands.cai", include_str!("../stdlib/commands.cai")),
    ("actions.cai", include_str!("../stdlib/actions.cai")),
    ("parser.cai", include_str!("../stdlib/parser.cai")),
    ("numbers.cai", include_str!("../stdlib/numbers.cai")),
    ("verbs.cai", include_str!("../stdlib/verbs.cai")),
];

const FILE_LIMIT: usize = 20;

/// What a `when` can end with, to leave out the more general versions.
pub const INSTEAD: &str = "instead";

/// Whether the text of a test ends by saying that its version is `instead`
/// of others.
pub fn says_instead(test: &str) -> bool {
    test.trim_end().strip_suffix(INSTEAD).is_some_and(|rest| rest.ends_with(char::is_whitespace))
}

/// What to do about a pattern that there is one of already.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum How {
    /// It is a mistake, as in a file, where there is no first or last.
    New,
    /// There has to be one. This is `replace def`.
    Replace,
    /// Take its place, as code run twice has to.
    Either,
}

/// What to define. A file's `def` and `@define` both come to one of these,
/// and `Vm::define` is all that adds a pattern.
pub struct New {
    pub group: Name,
    pub level: Option<Level>,
    pub elems: Vec<Elem>,
    /// The pattern as written, with its holes in round brackets.
    pub head: String,
    /// `provided` or `when` and what follows as written, and that as code.
    pub test: Option<(String, Body)>,
    pub body: Body,
    pub how: How,
    pub file: Name,
    pub line: usize,
}

/// Where the parts of a `def` are, in the source it is written in.
pub(crate) struct Written {
    pub group: Name,
    /// The name of its level, if it gives one.
    pub level: Option<String>,
    pub head: (usize, usize),
    /// From `provided` or `when` to the end of the test, and where the test
    /// itself is.
    pub test: Option<((usize, usize), (usize, usize))>,
    /// Where its body begins, and whether that is a block.
    pub body: Option<(usize, bool)>,
    /// Where the pattern ends, or the test if there is one.
    pub end: usize,
    pub how: How,
}

/// Past what is at `at`: one character, or all of a quote or of brackets.
fn past_brackets(input: &[Sym], at: usize, line_end: usize) -> usize {
    let mut depth = 0;
    let mut quoted = false;
    let mut escaped = false;
    for (p, sym) in input.iter().enumerate().take(line_end).skip(at) {
        match char_of(*sym) {
            _ if escaped => escaped = false,
            Some('\\') if quoted => escaped = true,
            Some('"') => quoted = !quoted,
            Some('(' | '{' | '[') if !quoted => depth += 1,
            Some(')' | '}' | ']') if !quoted => depth -= 1,
            _ => {}
        }
        if depth <= 0 && !quoted {
            return p + 1;
        }
    }
    line_end
}

/// Whether there is an equals sign before the end of the line that isn't in
/// brackets, a quote or a comment.
fn equals_outside(input: &[Sym], mut at: usize, line_end: usize) -> bool {
    while at < line_end {
        if input[at..].starts_with(&chars("//")) {
            return false;
        }
        if input[at..].starts_with(&chars(" = ")) {
            return true;
        }
        at = past_brackets(input, at, line_end);
    }
    false
}

/// Where the literal at `at` ends, if what is after it shows that the = before
/// it is part of a test: a body, or more of the test and then a body.
fn literal_tested(input: &[Sym], at: usize, line_end: usize) -> Option<usize> {
    let starts = |p: usize, text: &str| input[p..line_end].starts_with(&chars(text));
    let end = match char_of(*input.get(at)?)? {
        '"' | '[' => past_brackets(input, at, line_end),
        _ => {
            let is_part = |sym: &Sym| char_of(*sym).is_some_and(|c| c.is_alphanumeric());
            let from = if starts(at, "-") { at + 1 } else { at };
            let end = from + input[from..line_end].iter().take_while(|sym| is_part(sym)).count();
            let word: String = input[from..end].iter().filter_map(|c| char_of(lower(*c))).collect();
            let is_number = !word.is_empty() && word.chars().all(|c| c.is_ascii_digit());
            if !is_number && (from > at || !["true", "false", "nothing"].contains(&word.as_str())) {
                return None;
            }
            end
        }
    };
    let goes_on = [" and ", " or "].iter().any(|word| starts(end, word));
    (starts(end, " = ") || starts(end, " {") || (goes_on && body_outside(input, end, line_end))).then_some(end)
}

/// Whether an = or a block is still to come on this line.
fn body_outside(input: &[Sym], at: usize, line_end: usize) -> bool {
    equals_outside(input, at, line_end) || input[at..line_end].iter().rev().find(|sym| !is_blank(**sym)) == Some(&('{' as Sym))
}

/// Whether every hole of a pattern takes any value, as those of one with
/// versions have to: which to run is chosen by value.
pub(crate) fn takes_values(elems: &[Elem], has_versions: bool) -> Result<bool, String> {
    let mut names: Vec<&Name> = Vec::new();
    let mut only_values = true;
    for elem in elems {
        let Elem::Hole { name, kind } = elem else { continue };
        if names.contains(&name) {
            return Err(format!("two holes are called {name}"));
        }
        names.push(name);
        if parse_kind("", &Levels::default()).as_ref() != Ok(kind) {
            if has_versions {
                return Err(format!("which version to use is chosen by value, so a def with \"when\" can only have holes that take values, and ({name}) has a kind; \"provided\" can test what was read"));
            }
            only_values = false;
        }
    }
    Ok(only_values)
}

fn already(new: &Def, old: &Def) -> String {
    if old.line == 0 {
        return format!("\"{}\" is already defined {}; write \"replace def\" to take its place", new.head, old.file);
    }
    format!("\"{}\" is already defined at {}:{}; write \"replace def\" to take its place", new.head, old.file, old.line)
}

fn nothing_to_replace(new: &Def) -> String {
    format!("there is no \"{}\" to replace; write \"def\" without \"replace\" to make a new one", new.head)
}

/// Whether a file, by name, is one of the standard library's.
pub fn in_library(file: &str) -> bool {
    file == "boot.cai" || LIBRARY.iter().any(|(name, _)| *name == file)
}

pub(crate) fn sentence(message: &str) -> String {
    let line = crate::english::capital(message.trim());
    if line.ends_with(['.', '!', '?']) { line } else { format!("{line}.") }
}

/// What is wrong with a line, which has no file to say the line of. Nearly
/// anything can come next in ordinary code, so that isn't said.
pub(crate) fn unread(why: &str, is_phrase: bool) -> String {
    let why = why.trim_start_matches(|c: char| c == ':' || c == ' ' || c.is_ascii_digit());
    let why = why.lines().next().unwrap_or(why);
    sentence(if is_phrase { why.split(" Expected ").next().unwrap_or(why) } else { why })
}

/// Write the standard library's files into a folder, for reading.
pub fn write_library(folder: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    for (name, text) in LIBRARY.iter().chain([&("boot.cai", BOOT)]) {
        std::fs::write(folder.join(name), text)?;
    }
    Ok(())
}

impl Vm {
    /// Compile a story: everything at its top level runs now, and the
    /// world left behind is the story.
    pub fn compile_story(&mut self, path: &Path) -> Result<(), Vec<String>> {
        let text = std::fs::read_to_string(path).map_err(|e| vec![format!("{}: {e}", path.display())])?;
        self.dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        self.compile_text(&text, &name)
    }

    pub fn compile_text(&mut self, text: &str, name: &str) -> Result<(), Vec<String>> {
        self.begin();
        self.expect_library(text);
        self.run_source(text, name);
        self.finish()
    }

    /// Read a story as far as its second pass, and no further: nothing in a
    /// body is looked at until it is wanted.
    pub(crate) fn read_text(&mut self, text: &str, name: &str) {
        self.begin();
        self.expect_library(text);
        self.run_source(text, name);
    }

    /// What is read before every story.
    pub(crate) fn begin(&mut self) {
        self.unfit = Some(Vec::new());
        let is_new = self.world.defs.is_empty();
        self.run_source(BOOT, "boot.cai");
        self.fresh = is_new;
    }

    /// See to all that waits until a story has been read.
    pub(crate) fn finish(&mut self) -> Result<(), Vec<String>> {
        for (file, line, object, property) in self.unfit.take().unwrap_or_default() {
            if let Some(why) = self.world.misfit(object, property) {
                self.errors.push(format!("{file}:{line}: {why}"));
            }
        }
        self.world.story = self.world.seen.iter().fold(0xcbf2_9ce4_8422_2325, |hash: u64, file| (hash ^ file).wrapping_mul(0x0000_0100_0000_01b3));
        // Bodies are matched as they are wanted, so match the rest now to
        // find their mistakes
        let library = self.world.library.clone();
        for index in 0..self.world.defs.len() {
            if matches!(self.world.defs[index].body, Body::Source { .. }) && !library.as_ref().is_some_and(|l| l.has(index)) {
                if let Err(message) = self.compiled(index) {
                    self.errors.push(message);
                }
            }
        }
        self.check_modes();
        let mut errors: Vec<String> = Vec::new();
        for error in std::mem::take(&mut self.errors) {
            if !errors.contains(&error) {
                errors.push(error);
            }
        }
        if errors.is_empty() { Ok(()) } else { Err(errors) }
    }

    /// Find what is told and can only be asked, and the other way about.
    fn check_modes(&mut self) {
        let mut checker = Checker::default();
        let library = self.world.library.clone();
        for index in 0..self.world.defs.len() {
            if library.as_ref().is_some_and(|l| l.is_checked(index)) {
                continue;
            }
            if let Err(wrong) = checker.definition(self, index) {
                let def = &self.world.defs[index];
                let line = if wrong.line > 0 { wrong.line as usize } else { def.line };
                self.errors.push(format!("{}:{line}: {}", def.file, wrong.what));
            }
        }
        let theirs = library.map(|l| l.statements()).unwrap_or_default();
        for (file, line, node) in theirs.into_iter().chain(std::mem::take(&mut self.statements)) {
            if let Err(wrong) = checker.statement(self, &node) {
                let line = if wrong.line > 0 { wrong.line as usize } else { line };
                self.errors.push(format!("{file}:{line}: {}", wrong.what));
            }
        }
    }

    /// Text as a stream, with `#name` made one symbol. A # that no letter
    /// follows is only a #, and so is `\#`.
    pub fn read_source(&mut self, text: &str) -> Vec<Sym> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text).replace("\r\n", "\n");
        let mut stream = Vec::with_capacity(text.len());
        let mut rest = text.as_str();
        while let Some(c) = rest.chars().next() {
            if rest.starts_with("\\#") {
                stream.push('#' as Sym);
                rest = &rest[2..];
            } else if c == '#' && rest[1..].starts_with(char::is_alphabetic) {
                let name: String = rest[1..].chars().take_while(|c| c.is_alphanumeric() || *c == '-').collect();
                stream.push(self.world.meta(&name));
                rest = &rest[1 + name.len()..];
            } else {
                stream.push(c as Sym);
                rest = &rest[c.len_utf8()..];
            }
        }
        stream
    }

    /// The text of a file, as an editor has it if one does.
    pub(crate) fn beside(&self, path: &Path) -> Option<String> {
        // The program's own images have nothing in them from anywhere else
        if self.only_library {
            return None;
        }
        let unsaved = self.unsaved.get(&crate::complete::place(path)).cloned();
        unsaved.or_else(|| std::fs::read_to_string(path).ok())
    }

    pub fn use_file(&mut self, file: &str) -> Result<(), String> {
        if self.take_library(file) {
            return Ok(());
        }
        let path = self.dir.join(file);
        let base = Path::new(file).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let beside = self.beside(&path);
        if let Some(sources) = &mut self.sources {
            sources.push((path.clone(), beside.as_ref().map(|text| hash_text(text))));
        }
        let (text, dir) = match beside {
            Some(text) => (text, path.parent().map(Path::to_path_buf).unwrap_or_default()),
            None => match LIBRARY.iter().find(|(name, _)| name.eq_ignore_ascii_case(file)) {
                Some((_, text)) => (text.to_string(), self.dir.clone()),
                None => return Err(format!("there is no file {file} here or in the standard library")),
            },
        };
        let outer = std::mem::replace(&mut self.dir, dir);
        self.run_source(&text, &base);
        self.dir = outer;
        Ok(())
    }

    /// Both passes over one file, unless it has been read before.
    fn run_source(&mut self, text: &str, file: &str) {
        let mut input = self.read_source(text);
        // The last line ends as the others do
        input.push('\n' as Sym);
        let input = Rc::new(input);
        let print = self.fingerprint(&input);
        if Rc::make_mut(&mut self.world.seen).insert(print) {
            if let Some(read) = &mut self.read {
                read.push((file.into(), text.replace("\r\n", "\n").into()));
            }
            // Whatever stopped it is in the errors
            let _ = self.read_through(input, file, false);
        }
    }

    /// Read some source during play, both passes over it, as if it were at
    /// the end of the story: a `def`, a new thing or variable, or ordinary
    /// code. Gives what the last statement did, or what's wrong with it.
    pub(crate) fn run_in_play(&mut self, text: &str) -> Result<Outcome, String> {
        let mut input = self.read_source(text);
        input.push('\n' as Sym);
        let input = Rc::new(input);
        let outer = std::mem::replace(&mut self.stream, input.clone());
        let errors = std::mem::take(&mut self.errors);
        let statements = std::mem::take(&mut self.statements);
        let result = self.read_through(input, "", true);
        // Its mistakes are to be found now, and not when it is used
        if self.errors.is_empty() && !matches!(result, Err(Signal::Host(_))) {
            let mut checker = Checker::default();
            for index in 0..self.world.defs.len() {
                let def = self.world.defs[index].clone();
                if !def.file.is_empty() || !matches!(def.body, Body::Source { .. }) {
                    continue;
                }
                match self.compiled(index) {
                    Err(message) => self.errors.push(message),
                    Ok(_) => if let Err(wrong) = checker.definition(self, index) {
                        self.errors.push(wrong.what);
                    },
                }
            }
        }
        self.statements = statements;
        self.stream = outer;
        let wrong = std::mem::replace(&mut self.errors, errors);
        match wrong.into_iter().next() {
            Some(message) => Err(message),
            None => Ok(result),
        }
    }

    /// The same for a story that does it, in the middle of a turn. One with a
    /// mistake in it changes nothing and says nothing, and gives what is wrong.
    pub(crate) fn try_source(&mut self, text: &str) -> Result<Result<Value, String>, Signal> {
        let before = self.world.clone();
        let said = self.out.clone();
        let heard = self.sounds.borrow().effects.clone();
        let outer = (self.take_named(), self.item.take());
        let result = self.run_in_play(text.trim());
        self.put_named(outer.0);
        self.item = outer.1;
        match result {
            Ok(result) => result.map(Ok),
            Err(why) => {
                self.replace_world(before);
                // `@input` has shown what there was by then
                if self.out.starts_with(&said) {
                    self.out.truncate(said.len());
                } else {
                    self.out.clear();
                }
                let effects = &mut self.sounds.borrow_mut().effects;
                effects.truncate(if effects.starts_with(&heard) { heard.len() } else { 0 });
                Ok(Err(unread(&why, true)))
            }
        }
    }

    /// Both passes over some source. In play, what a statement returned or
    /// what it stopped for is given back, and the first mistake ends it.
    fn read_through(&mut self, input: Rc<Vec<Sym>>, file: &str, in_play: bool) -> Outcome {
        let already = self.errors.len();
        let before = self.world.objects.len();
        let mut last = Value::Nothing;
        let breaks: Vec<usize> = (0..input.len()).filter(|p| input[*p] == '\n' as Sym).collect();
        let line_of = |pos: usize| 1 + breaks.partition_point(|b| *b < pos);
        let mut statements = Vec::new();
        let mut perhaps = Vec::new();
        let mut pos = 0;
        loop {
            let mut matcher = Matcher::new(input.clone(), Vec::new());
            pos = matcher.skip_lines(self, pos);
            if pos >= input.len() {
                break;
            }
            match self.definition(&mut matcher, pos, file, line_of(pos)) {
                Some(Ok(end)) => {
                    self.fresh = false;
                    pos = end;
                    continue;
                }
                Some(Err(message)) => {
                    self.fresh = false;
                    self.errors.push(format!("{file}:{}: {message}", line_of(pos)));
                    pos = matcher.statement_end(self, pos, None);
                    continue;
                }
                None => {}
            }
            matcher.only(self, pos);
            let found = matcher.group(self, pos, &"declaration".into(), 0);
            if let Some(reading) = best(pos, &found) {
                // In "flag is gold is 5" the name could end in two places
                let ways = match &*reading.node {
                    Node::Choice { options, .. } if options.iter().all(|o| self.only_perhaps(o)) => options.clone(),
                    _ => vec![reading.node.clone()],
                };
                for way in ways {
                    if let Err(signal) = self.eval(&way, Mode::Evaluate) {
                        self.report(file, line_of(pos), signal);
                    }
                }
                perhaps.extend(self.perhaps.drain(..).map(|name| (name, pos)));
            }
            self.fresh = false;
            statements.push(pos);
            pos = Matcher::new(input.clone(), Vec::new()).statement_end(self, pos, None);
        }
        self.declare_set(&input, perhaps);
        // Those that statements make, as "a new coin" does, are set up by that
        let declared = before..self.world.objects.len();
        let breaks = Rc::new(breaks.clone());
        for start in statements {
            if in_play && !self.errors.is_empty() {
                break;
            }
            if self.errors.len() - already >= FILE_LIMIT {
                self.errors.push(format!("{file}: and perhaps more; I stopped after {FILE_LIMIT}"));
                break;
            }
            let mut matcher = Matcher::new(input.clone(), Vec::new()).from_line(1, breaks.clone());
            matcher.runs_now = in_play;
            matcher.only(self, start);
            match self.whole(&mut matcher, start, &"phrase".into(), 0, file, 1) {
                Err(message) => self.errors.push(message),
                Ok(node) => match self.eval(&node, Mode::Assert) {
                    Err(signal @ (Signal::Stop | Signal::Host(_))) if in_play => return Err(signal),
                    Err(signal) => self.report(file, line_of(start), signal),
                    // What it uses may not be defined yet
                    Ok(value) => {
                        last = value;
                        self.statements.push((file.into(), line_of(start), node));
                    }
                },
            }
            for unfit in self.unfit.iter_mut().flatten().filter(|unfit| unfit.1 == 0) {
                (unfit.0, unfit.1) = (file.into(), line_of(start));
            }
        }
        if in_play && self.errors.is_empty() {
            self.set_up(declared)?;
        }
        Ok(last)
    }

    /// Do for things declared in play what the library does for all the rest
    /// as play begins. A story without the library has nothing to do.
    fn set_up(&mut self, declared: std::ops::Range<usize>) -> Result<(), Signal> {
        if declared.is_empty() {
            return Ok(());
        }
        let input = Rc::new(chars("if it is not abstract {set up it}\n"));
        let mut matcher = Matcher::new(input.clone(), Vec::new());
        matcher.only(self, 0);
        let Ok(code) = self.whole(&mut matcher, 0, &"phrase".into(), 0, "", 1) else { return Ok(()) };
        for id in declared {
            let outer = self.world.it.replace(Value::Object(id as u32));
            let result = self.eval(&code, Mode::Assert);
            self.world.it = outer;
            match result {
                Err(signal @ (Signal::Stop | Signal::Host(_))) => return Err(signal),
                Err(signal) => self.report("", 1, signal),
                Ok(_) => {}
            }
        }
        Ok(())
    }

    /// Whether a declaration is only `@declare-if-set`.
    fn only_perhaps(&mut self, node: &Rc<Node>) -> bool {
        let Node::Call { def, .. } = &**node else { return false };
        self.compiled(*def).is_ok_and(|body| matches!(&*single(&body), Node::Host { name: HostCall::DeclareIfSet, .. }))
    }

    /// Declare variables from the lines that set them, as `chips is 100`
    /// does. Every other name in the file is known by now, so what is left
    /// is new. A line that wouldn't set it, as in `the lmap is lit`, is
    /// left to be a mistake.
    fn declare_set(&mut self, input: &Rc<Vec<Sym>>, perhaps: Vec<(String, usize)>) {
        let mut left: Vec<(String, usize, u32)> = Vec::new();
        for (name, pos) in perhaps {
            // `gold + 1 is 5` is only a question, and `glod + 1` no name
            let plain = name.split(' ').all(|word| word.starts_with(char::is_alphanumeric));
            // `cards is 5` could be read with a class called card, but
            // means nothing that way. `n is 5` isn't about north either
            let is_new = |vm: &mut Vm| vm.world.plurals.contains_key(&name) || vm.world.aliases.contains_key(&name) || vm.read_whole(input, pos).is_none();
            if plain && !self.world.names.contains_key(&name) && is_new(self) {
                self.world.variables.push(Value::Nothing);
                left.push((name, pos, self.world.variables.len() as u32 - 1));
            }
        }
        // One can use another that is further down, so go round until no
        // more can be read
        loop {
            let before = left.len();
            left.retain(|(name, pos, id)| {
                if self.world.names.contains_key(name) {
                    return false;
                }
                self.adding_name(name);
                Rc::make_mut(&mut self.world.names).insert(name.clone(), Entity::Variable(*id));
                let sets = self.sets(input, *pos, name, *id);
                if !sets {
                    Rc::make_mut(&mut self.world.names).remove(name);
                }
                !sets
            });
            if left.is_empty() || left.len() == before {
                return;
            }
        }
    }

    /// What the whole statement at `pos` is, if it can be read.
    fn read_whole(&mut self, input: &Rc<Vec<Sym>>, pos: usize) -> Option<Rc<Node>> {
        let mut matcher = Matcher::new(input.clone(), Vec::new());
        matcher.only(self, pos);
        let found = matcher.group(self, pos, &"phrase".into(), 0);
        let whole: Vec<Reading> = found.iter().filter(|r| matcher.ends_line(self, r.end)).cloned().collect();
        best(pos, &whole).map(|reading| reading.node)
    }

    /// Whether the line at `pos` is a variable, a word, and a value for it.
    fn sets(&mut self, input: &Rc<Vec<Sym>>, pos: usize, name: &str, id: u32) -> bool {
        let Some(node) = self.read_whole(input, pos) else { return false };
        let Node::Call { def, args } = &*node else { return false };
        let is_phrase = |e: &Elem| matches!(e, Elem::Hole { kind: Kind::Group { group, .. }, .. } if &**group == "phrase");
        let [first, Elem::Space, Elem::Literal(word), Elem::Space, last] = &self.world.defs[*def].elems[..] else { return false };
        // In "glod is 1 or gold is 2" the name isn't all but the last of it
        let plural = plural_of(word);
        if name.split(' ').any(|w| chars(w) == *word || Some(w) == plural) {
            return false;
        }
        // "Chips are 100" is a variable, but "Ann and Bob are people" is a
        // mistake
        let line: String = input[pos..].iter().take_while(|c| **c != '\n' as Sym).filter_map(|c| char_of(lower(*c))).collect();
        if name.split(' ').any(|w| w == "and") && line.contains(&format!("{name} are ")) {
            return false;
        }
        let [(_, Arg::Run(to) | Arg::Unrun(to)), (_, Arg::Run(value) | Arg::Unrun(value))] = &args[..] else { return false };
        is_phrase(first) && is_phrase(last) && **to == Node::Variable(id) && !matches!(**value, Node::Literal(Value::Property(_)))
    }

    fn report(&mut self, file: &str, line: usize, signal: Signal) {
        let what = match signal {
            Signal::Fault(message) => message,
            Signal::Stop => "nothing here can be stopped".into(),
            Signal::Return(..) => "there is nothing here to return from".into(),
            Signal::Host(_) => "that can only be done in play".into(),
        };
        self.errors.push(format!("{file}:{line}: {what}"));
    }

    /// A hash of a file that comments, spacing and line endings don't
    /// change.
    fn fingerprint(&mut self, input: &Rc<Vec<Sym>>) -> u64 {
        let mut matcher = Matcher::new(input.clone(), Vec::new());
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        let mut feed = |sym: Sym| {
            for byte in sym.to_le_bytes() {
                hash = (hash ^ byte as u64).wrapping_mul(0x0000_0100_0000_01b3);
            }
        };
        let has_quotes = self.world.groups.contains_key("string");
        let mut pos = 0;
        while pos < input.len() {
            let after = matcher.skip_lines(self, pos);
            if after > pos {
                // Space at either end of the file is no difference either
                if pos > 0 && after < input.len() {
                    feed(' ' as Sym);
                }
                pos = after;
                continue;
            }
            let quoted = if has_quotes { matcher.longest(self, pos, "string") } else { None };
            let end = quoted.filter(|e| *e > pos).unwrap_or(pos + 1);
            for sym in &input[pos..end] {
                // A metacharacter's number is only the order they came in
                if let Some(Meta::Named(name)) = self.world.meta_of(*sym) {
                    feed('#' as Sym);
                    name.chars().for_each(|c| feed(c as Sym));
                } else {
                    feed(if quoted.is_some() { *sym } else { lower(*sym) });
                }
            }
            pos = end;
        }
        hash
    }

    // def and level

    /// Take in the `def` or `level` at `pos`, if there is one.
    /// Gives where it ends.
    fn definition(&mut self, matcher: &mut Matcher, pos: usize, file: &str, line: usize) -> Option<Result<usize, String>> {
        let input = matcher.input.clone();
        let line_end = (pos..input.len()).find(|p| input[*p] == '\n' as Sym).unwrap_or(input.len());
        let written: String = input[pos..line_end].iter().filter_map(|c| char_of(*c)).collect();
        if let Some(level) = new_level(&written, &self.world.levels) {
            return Some(level.map(|(name, level)| {
                Rc::make_mut(&mut self.world.levels).insert(name, level);
                line_end
            }));
        }
        Some(self.written(matcher, pos)?.and_then(|written| self.define_written(matcher, written, file, line)))
    }

    /// Define what a file's `def` says. Its body and its test are kept as
    /// source, since they can use what is further down.
    fn define_written(&mut self, matcher: &mut Matcher, written: Written, file: &str, line: usize) -> Result<usize, String> {
        let input = matcher.input.clone();
        let body = |from: usize, to: usize, group: &str| Body::Source { text: Rc::new(input[from..to].to_vec()), line, group: group.into() };
        // A version can say `instead` after its body as well as after its
        // test, and is kept as if it had been after the test
        let mut test = written.test.map(|(all, only)| (show(&self.world, &input[all.0..all.1]), only));
        let mut is_instead = None;
        if let (Some((words, _)), Some((start, _))) = (&mut test, &written.body) {
            if words.starts_with("when ") && !says_instead(words) {
                is_instead = matcher.ends_instead(self, *start);
                if is_instead.is_some() {
                    *words = format!("{} {INSTEAD}", words.trim_end());
                }
            }
        }
        let (end, meaning) = match written.body {
            None => (written.end, Body::Source { text: Rc::new(chars("@nothing()")), line, group: "phrase".into() }),
            Some((start, is_block)) => {
                let end = matcher.statement_end(self, start, None);
                (end, body(start, is_instead.unwrap_or(end), if is_block { "tail" } else { "phrase" }))
            }
        };
        let level = written.level.as_deref().map(|name| parse_level(name, &self.world.levels)).transpose()?;
        let elems = parse_pattern(&input[written.head.0..written.head.1], false, &self.world.levels)?;
        // A test in braces could be anything's, so it is a phrase
        let test = test.map(|(words, only)| (words, body(only.0, only.1, "phrase")));
        let head = show(&self.world, &input[written.head.0..written.head.1]);
        self.define(New { group: written.group, level, elems, head, test, body: meaning, how: written.how, file: file.into(), line })?;
        Ok(end)
    }

    /// Find the parts of the `def` at `pos`, if there is one. This is all
    /// that knows how one is written.
    pub(crate) fn written(&mut self, matcher: &mut Matcher, pos: usize) -> Option<Result<Written, String>> {
        let input = matcher.input.clone();
        let starts = |at: usize, text: &str| {
            input.len() >= at + text.len() && text.bytes().zip(&input[at..]).all(|(a, b)| a as Sym == lower(*b))
        };
        let how = if starts(pos, "replace def ") { How::Replace } else { How::New };
        let at = if how == How::Replace { pos + "replace ".len() } else { pos };
        starts(at, "def ").then(|| self.parts(matcher, at + "def ".len(), how))
    }

    fn parts(&mut self, matcher: &mut Matcher, mut at: usize, how: How) -> Result<Written, String> {
        let input = matcher.input.clone();
        let line_end = (at..input.len()).find(|p| input[*p] == '\n' as Sym).unwrap_or(input.len());
        let mut group: Name = "phrase".into();
        let mut level = None;

        // `in group at level:`
        let intro_end = (at..line_end).find(|p| input[*p] == ':' as Sym || input[*p] == '(' as Sym || input[*p] < 0);
        let intro: String = input[at..intro_end.unwrap_or(line_end)].iter().filter_map(|c| char_of(*c)).collect::<String>().to_lowercase();
        let words: Vec<&str> = intro.split_whitespace().collect();
        if intro_end.is_some_and(|p| input[p] == ':' as Sym) {
            let known = match words[..] {
                ["in", name] => {
                    group = name.into();
                    true
                }
                ["at", written] => {
                    level = Some(written.to_string());
                    true
                }
                ["in", name, "at", written] => {
                    group = name.into();
                    level = Some(written.to_string());
                    true
                }
                _ => false,
            };
            if known {
                at = intro_end.unwrap_or(at) + 1;
            }
        }
        while input.get(at).copied().is_some_and(is_blank) {
            at += 1;
        }

        // The head runs to ` = `, or to a brace that isn't part of it. After
        // it can be a guard, or in ordinary code, when this version is for
        let is_code = group == *phrase();
        let mut p = at;
        let mut test = None;
        // One in a group can be only a pattern, where that is all that
        // matters. Leaving out what a command does is still a mistake
        let bodiless = !["phrase", "root", "command"].contains(&&*group);
        // Where the last = that was part of the test had all it needed
        let mut tested = None;
        let (head_end, body) = loop {
            if bodiless && p > at {
                let after = matcher.skip_blank(self, p);
                if after >= input.len() || input[after] == '\n' as Sym {
                    break (p, None);
                }
            }
            if p >= line_end {
                return Err("a def needs = and what it means, or a block".into());
            }
            let is_testing = test.is_some_and(|(t, word): (usize, &str)| t + word.len() <= p);
            if let Some((_, _, end)) = hole_at(&input, p, '(', ')') {
                p = end;
            } else if is_testing && input[p] == '(' as Sym {
                p = past_brackets(&input, p, line_end);
            } else if input[p..].starts_with(&chars(" = ")) {
                // Nothing can be put in a 5, so in "when n = 5 = 6" the first
                // is part of the test, and the one after the 5 ends it. "When
                // n = m = 6" could end its test at either
                if is_testing && tested != Some(p) {
                    tested = literal_tested(&input, p + 3, line_end);
                    if let Some(end) = tested {
                        p = end;
                        continue;
                    }
                }
                if is_testing && tested.is_none() && equals_outside(&input, p + 3, line_end) {
                    return Err("this could mean two things, as there is an = in the test or in what comes after it. Write \"is\" there, or put it in round brackets".into());
                }
                break (p, Some((p + 3, false)));
            } else if input[p] == '{' as Sym && hole_at(&input, p + 1, '(', ')').is_none() && p > at {
                break (p, Some((p, true)));
            } else {
                for word in [" provided ", " when "] {
                    if test.is_none() && (is_code || word == " provided ") && input[p..].starts_with(&chars(word)) {
                        test = Some((p, word));
                    }
                }
                p += 1;
            }
        };
        // In `def scope when = ...` there is nothing for it to test
        let test = test.filter(|(t, word)| t + word.len() <= head_end).map(|(from, word)| {
            let mut to = head_end;
            while to > at && is_blank(input[to - 1]) {
                to -= 1;
            }
            // What comes after `when` can end in `instead`
            let last = chars(&format!(" {INSTEAD}"));
            let is_instead = word == " when " && input[at..to].ends_with(&last);
            ((from + 1, to), (from + word.len(), if is_instead { to - last.len() } else { to }))
        });
        let head = (at, test.map_or(head_end, |((from, _), _)| from - 1));
        Ok(Written { group, level, head, test, body, end: head_end, how })
    }

    /// Add a pattern. Everything that does comes through here.
    pub(crate) fn define(&mut self, new: New) -> Result<usize, String> {
        let New { group, level, elems, head, test, body, how, file, line } = new;
        let is_code = group == *phrase();
        let is_version = test.as_ref().is_some_and(|(words, _)| words.starts_with("when "));
        if is_version && !is_code {
            return Err("only ordinary code has versions, so anything else is tested with \"provided\"".into());
        }
        // One whose holes are all values can have versions
        let routine = takes_values(&elems, is_version)? && is_code && (is_version || test.is_none());
        // The test counts as part of the head, so one pattern can be
        // defined several times with different ones
        let whole = format!("{head} {}", test.as_ref().map_or("", |(words, _)| words));
        let mut def = Def {
            group,
            level: level.unwrap_or_else(|| if is_code { code_level(&elems) } else { group_level(&elems) }),
            head: whole.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase(),
            params: params(&elems),
            elems,
            guard: None,
            routine,
            when: None,
            instead: is_version && test.as_ref().is_some_and(|(words, _)| says_instead(words)),
            body,
            file,
            line,
            compiled: Default::default(),
            code: Default::default(),
        };
        // What replaces another groups as it did, unless it says
        if level.is_none() && how != How::New {
            if let Some(old) = self.known_def(&def) {
                def.level = self.world.defs[old].level;
            }
        }
        // A hole is for one or the other, by its name alone
        if !routine && self.world.scopes.contains_key(&def.group) {
            return Err(format!("\"{0}\" is already a scope, so it can't be a group too; give one of them another name", def.group));
        }
        if let Some((_, body)) = test {
            let tested = Def { group: "guard".into(), head: format!("in {}: {}", def.group, def.head), body, compiled: Default::default(), ..def.clone() };
            if routine {
                def.when = Some(self.keep_def(tested));
            } else {
                // What this replaces needn't have had a test
                def.guard = Some(self.add_def(tested, if how == How::New { How::New } else { How::Either })?);
            }
        }
        if !routine {
            return self.add_def(def, how);
        }
        // `scope nearby` is where a hole like `[x: nearby]` looks
        let scope = match &def.elems[..] {
            [Elem::Literal(word), Elem::Space, Elem::Literal(name)] if *word == chars("scope") => {
                Some(name.iter().filter_map(|c| char_of(*c)).collect::<String>())
            }
            _ => None,
        };
        if let Some(name) = &scope {
            if self.known_group(name) || self.world.groups.contains_key(&Name::from(name.as_str())) {
                return Err(format!("\"{name}\" is already a group, so it can't be a scope too; give one of them another name"));
            }
        }
        let index = self.add_routine(def, level, how)?;
        if let Some(name) = scope {
            self.adding_scope(&name);
            Rc::make_mut(&mut self.world.scopes).insert(name.as_str().into(), index);
        }
        Ok(index)
    }

    /// Keep a definition that is only reached through another.
    fn keep_def(&mut self, def: Def) -> usize {
        Rc::make_mut(&mut self.world.defs).push(Rc::new(def));
        self.world.defs.len() - 1
    }

    /// Add a routine, or another version of one already made. It is the
    /// same routine if only its holes are called something else. `level` is
    /// the one it says, if it does.
    fn add_routine(&mut self, mut def: Def, level: Option<Level>, how: How) -> Result<usize, String> {
        let form = shape(&def.elems);
        let group = self.world.groups.get("phrase").cloned().unwrap_or_default();
        let known = group.iter().copied().find(|i| {
            let old = &self.world.defs[*i];
            old.routine && old.elems.len() == form.len() && shape(&old.elems) == form
        });
        let Some(index) = known else {
            if how == How::Replace {
                return Err(nothing_to_replace(&def));
            }
            if def.when.is_none() {
                return self.add_def(def, How::New);
            }
            let holder = Def { when: None, instead: false, ..def.clone() };
            let version = self.keep_def(def);
            return self.add_def(Def { body: Body::Versions(vec![version]), ..holder }, How::New);
        };
        self.unfolded.clear();
        self.heads.clear();
        self.forget_gives();
        self.ordered.clear();
        let old = self.world.defs[index].clone();
        // Every version is read in the same way, so it groups as the first
        let is_whole = how != How::New && def.when.is_none() && !matches!(old.body, Body::Versions(_));
        if level.is_some_and(|level| level != old.level) && !is_whole {
            return Err(format!("\"{}\" is at another level at {}:{}, and all its versions have to be at the same one", def.head, old.file, old.line));
        }
        def.level = level.unwrap_or(old.level);
        let mut versions = match &old.body {
            Body::Versions(versions) => versions.clone(),
            // Its only version so far, and this is to be instead of it
            _ if def.when.is_none() => {
                if how == How::New {
                    return Err(already(&def, &old));
                }
                self.replacing(index, &def);
                Rc::make_mut(&mut self.world.defs)[index] = Rc::new(def);
                return Ok(index);
            }
            _ if how == How::Replace => return Err(nothing_to_replace(&def)),
            _ => {
                let copy = self.keep_def((*old).clone());
                self.copied(index, copy);
                vec![copy]
            }
        };
        let same = versions.iter().position(|v| {
            let version = &self.world.defs[*v];
            if def.when.is_none() { version.when.is_none() } else { version.head == def.head }
        });
        match same {
            Some(at) if how != How::New => versions[at] = self.keep_def(def),
            Some(at) => return Err(already(&def, &self.world.defs[versions[at]])),
            None if how == How::Replace => return Err(nothing_to_replace(&def)),
            None => versions.insert(0, self.keep_def(def)),
        }
        let new = Def { body: Body::Versions(versions), compiled: Default::default(), code: Default::default(), ..(*old).clone() };
        self.replacing(index, &new);
        Rc::make_mut(&mut self.world.defs)[index] = Rc::new(new);
        Ok(index)
    }

    /// The pattern there already is with the same head in the same group.
    pub fn known_def(&self, def: &Def) -> Option<usize> {
        self.world.groups.get(&def.group)?.iter().copied().find(|i| self.world.defs[*i].head == def.head)
    }

    /// Add a pattern. One with the same head in the same group is a clash,
    /// or gives way in place, so that everything already using it follows.
    fn add_def(&mut self, def: Def, how: How) -> Result<usize, String> {
        // Conditions unfolded so far may have used what this replaces
        self.unfolded.clear();
        self.heads.clear();
        self.forget_gives();
        self.ordered.clear();
        match self.known_def(&def) {
            Some(index) if how != How::New => {
                self.replacing(index, &def);
                Rc::make_mut(&mut self.world.defs)[index] = Rc::new(def);
                Ok(index)
            }
            Some(index) => {
                Err(already(&def, &self.world.defs[index]))
            }
            None if how == How::Replace => Err(nothing_to_replace(&def)),
            None => {
                self.adding_pattern(&def);
                let index = self.world.defs.len();
                Rc::make_mut(&mut self.world.groups).entry(def.group.clone()).or_default().push(index);
                Rc::make_mut(&mut self.world.defs).push(Rc::new(def));
                Ok(index)
            }
        }
    }
}
