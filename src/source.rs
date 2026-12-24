//! Reading source: turning a file into a stream, `def`, and the two
//! passes. The first pass takes in every definition and declared name, so
//! that ordinary patterns and names can be used before the line that makes
//! them. The second runs the statements in order. A definition that
//! changes how text is divided up (`whitespace`, `delimited`) counts from the next
//! line, since finding the lines depends on it.

use crate::heads::phrase;
use crate::host::HostCall;
use crate::library::hash;
use crate::matcher::*;
use crate::modes::{single, Checker};
use crate::pattern::*;
use crate::vm::{Mode, Signal, Vm};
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

fn already(new: &Def, old: &Def) -> String {
    format!("\"{}\" is already defined at {}:{}; write \"replace def\" to take its place", new.head, old.file, old.line)
}

fn nothing_to_replace(new: &Def) -> String {
    format!("there is no \"{}\" to replace; write \"def\" without \"replace\" to make a new one", new.head)
}

/// Whether a file, by name, is one of the standard library's.
pub fn in_library(file: &str) -> bool {
    file == "boot.cai" || LIBRARY.iter().any(|(name, _)| *name == file)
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

    pub fn use_file(&mut self, file: &str) -> Result<(), String> {
        if self.take_library(file) {
            return Ok(());
        }
        let path = self.dir.join(file);
        let base = Path::new(file).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        // The program's own images have nothing in them from anywhere else
        let beside = if self.only_library { None } else { std::fs::read_to_string(&path).ok() };
        if let Some(sources) = &mut self.sources {
            sources.push((path.clone(), beside.as_ref().map(|text| hash(text.as_bytes()))));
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
        let already = self.errors.len();
        let mut input = self.read_source(text);
        // The last line ends as the others do
        input.push('\n' as Sym);
        let input = Rc::new(input);
        let print = self.fingerprint(&input);
        if !Rc::make_mut(&mut self.world.seen).insert(print) {
            return;
        }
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
                    if let Err(signal) = self.eval(&way, Mode::Ask) {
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
        let breaks = Rc::new(breaks.clone());
        for start in statements {
            if self.errors.len() - already >= FILE_LIMIT {
                self.errors.push(format!("{file}: and perhaps more; I stopped after {FILE_LIMIT}"));
                break;
            }
            let mut matcher = Matcher::new(input.clone(), Vec::new()).from_line(1, breaks.clone());
            matcher.only(self, start);
            match self.whole(&mut matcher, start, &"phrase".into(), 0, file, 1) {
                Err(message) => self.errors.push(message),
                Ok(node) => match self.eval(&node, Mode::Tell) {
                    Err(signal) => self.report(file, line_of(start), signal),
                    // What it uses may not be defined yet
                    Ok(_) => self.statements.push((file.into(), line_of(start), node)),
                },
            }
            for unfit in self.unfit.iter_mut().flatten().filter(|unfit| unfit.1 == 0) {
                (unfit.0, unfit.1) = (file.into(), line_of(start));
            }
        }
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
            // means nothing that way
            let is_new = |vm: &mut Vm| vm.world.plurals.contains_key(&name) || vm.read_whole(input, pos).is_none();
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
        let starts = |at: usize, text: &str| {
            let text = chars(text);
            input.len() >= at + text.len() && text.iter().zip(&input[at..]).all(|(a, b)| *a == lower(*b))
        };
        let mut at = pos;
        let replace = starts(at, "replace def ");
        if replace {
            at += "replace ".len();
        }
        if !starts(at, "def ") {
            return None;
        }
        at += "def ".len();
        Some(self.define(matcher, at, replace, file, line))
    }

    fn define(&mut self, matcher: &mut Matcher, mut at: usize, replace: bool, file: &str, line: usize) -> Result<usize, String> {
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
                    level = Some(parse_level(written, &self.world.levels)?);
                    true
                }
                ["in", name, "at", written] => {
                    group = name.into();
                    level = Some(parse_level(written, &self.world.levels)?);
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
        let mut only_head = None;
        let (head_end, body_start, tail) = loop {
            if bodiless && p > at {
                let after = matcher.skip_blank(self, p);
                if after >= input.len() || input[after] == '\n' as Sym {
                    only_head = Some(after);
                    break (p, p, false);
                }
            }
            if p >= line_end {
                return Err("a def needs = and what it means, or a block".into());
            }
            if let Some((_, _, end)) = hole_at(&input, p, '(', ')') {
                p = end;
            } else if input[p..].starts_with(&chars(" = ")) {
                break (p, p + 3, false);
            } else if input[p] == '{' as Sym && hole_at(&input, p + 1, '(', ')').is_none() && p > at {
                break (p, p, true);
            } else {
                for word in [" provided ", " when "] {
                    if test.is_none() && (is_code || word == " provided ") && input[p..].starts_with(&chars(word)) {
                        test = Some((p, word));
                    }
                }
                p += 1;
            }
        };
        // In `def things when = ...` there is nothing for it to test
        let test = test.filter(|(t, word)| t + word.len() <= head_end);
        let is_version = test.is_some_and(|(_, word)| word == " when ");
        let end = only_head.unwrap_or_else(|| matcher.statement_end(self, body_start, None));
        let elems = parse_pattern(&input[at..test.map_or(head_end, |(t, _)| t)], false, &self.world.levels)?;
        // One whose holes are all values can have versions, since which of
        // them to run is chosen by value
        let mut routine = is_code && (is_version || test.is_none());
        let mut names: Vec<&Name> = Vec::new();
        for elem in &elems {
            let Elem::Hole { name, kind } = elem else { continue };
            if names.contains(&name) {
                return Err(format!("two holes are called {name}"));
            }
            names.push(name);
            if parse_kind("", &self.world.levels).as_ref() != Ok(kind) {
                if is_version {
                    return Err(format!("which version to use is chosen by value, so a def with \"when\" can only have holes that take values, and ({name}) has a kind; \"provided\" can test what was read"));
                }
                routine = false;
            }
        }
        // What comes after `when` can end in `instead`
        let mut test_end = head_end;
        while test_end > at && is_blank(input[test_end - 1]) {
            test_end -= 1;
        }
        let instead = chars(" instead");
        let is_instead = is_version && input[at..test_end].ends_with(&instead);
        if is_instead {
            test_end -= instead.len();
        }
        // The guard counts as part of the head, so one pattern can be
        // defined several times with different ones
        let body = |from: usize, to: usize, group: &str| Body::Source { text: Rc::new(input[from..to].to_vec()), line, group: group.into() };
        let mut def = Def {
            group,
            level: level.unwrap_or_else(|| if is_code { code_level(&elems) } else { group_level(&elems) }),
            head: show(&self.world, &input[at..head_end]).split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase(),
            params: params(&elems),
            elems,
            guard: None,
            routine,
            when: None,
            instead: is_instead,
            body: match only_head {
                Some(_) => Body::Source { text: Rc::new(chars("@nothing()")), line, group: "phrase".into() },
                None => body(body_start, end, if tail { "tail" } else { "phrase" }),
            },
            file: file.into(),
            line,
            compiled: Default::default(),
            code: Default::default(),
        };
        // What replaces another groups as it did, unless it says
        if let (None, true, Some(old)) = (level, replace, self.known_def(&def)) {
            def.level = self.world.defs[old].level;
        }
        if let Some((from, word)) = test {
            // One in braces could be anything's, so it is a phrase
            let tested = Def {
                group: "guard".into(),
                head: format!("in {}: {}", def.group, def.head),
                body: body(from + word.len(), test_end, "phrase"),
                compiled: Default::default(),
                ..def.clone()
            };
            if routine {
                def.when = Some(self.keep_def(tested));
            } else {
                // What this replaces needn't have had a test
                let known = replace && self.known_def(&tested).is_some();
                def.guard = Some(self.add_def(tested, known)?);
            }
        }
        // A hole is for one or the other, by its name alone
        if !routine {
            if self.world.scopes.contains_key(&def.group) {
                return Err(format!("\"{0}\" is already what \"things {0}\" gives, so it can't have patterns too; call one of them something else", def.group));
            }
            return self.add_def(def, replace).map(|_| end);
        }
        // `things nearby` is where a hole like `[x: nearby]` looks
        let scope = match &def.elems[..] {
            [Elem::Literal(things), Elem::Space, Elem::Literal(name)] if *things == chars("things") => {
                Some(name.iter().filter_map(|c| char_of(*c)).collect::<String>())
            }
            _ => None,
        };
        if let Some(name) = &scope {
            if self.known_group(name) || self.world.groups.contains_key(&Name::from(name.as_str())) {
                return Err(format!("there are already patterns in \"{name}\", so a hole couldn't look in \"things {name}\"; call it something else"));
            }
        }
        let index = self.add_routine(def, level, replace)?;
        if let Some(name) = scope {
            self.adding_scope(&name);
            Rc::make_mut(&mut self.world.scopes).insert(name.as_str().into(), index);
        }
        Ok(end)
    }

    /// Keep a definition that is only reached through another.
    fn keep_def(&mut self, def: Def) -> usize {
        Rc::make_mut(&mut self.world.defs).push(Rc::new(def));
        self.world.defs.len() - 1
    }

    /// Add a routine, or another version of one already made. It is the
    /// same routine if only its holes are called something else. `level` is
    /// the one it says, if it does.
    fn add_routine(&mut self, mut def: Def, level: Option<Level>, replace: bool) -> Result<usize, String> {
        let form = shape(&def.elems);
        let group = self.world.groups.get("phrase").cloned().unwrap_or_default();
        let known = group.iter().copied().find(|i| {
            let old = &self.world.defs[*i];
            old.routine && old.elems.len() == form.len() && shape(&old.elems) == form
        });
        let Some(index) = known else {
            if replace {
                return Err(nothing_to_replace(&def));
            }
            if def.when.is_none() {
                return self.add_def(def, false);
            }
            let holder = Def { when: None, instead: false, ..def.clone() };
            let version = self.keep_def(def);
            return self.add_def(Def { body: Body::Versions(vec![version]), ..holder }, false);
        };
        self.unfolded.clear();
        self.heads.clear();
        self.ordered.clear();
        let old = self.world.defs[index].clone();
        // Every version is read in the same way, so it groups as the first
        let is_whole = replace && def.when.is_none() && !matches!(old.body, Body::Versions(_));
        if level.is_some_and(|level| level != old.level) && !is_whole {
            return Err(format!("\"{}\" is at another level at {}:{}, and all its versions have to be at the same one", def.head, old.file, old.line));
        }
        def.level = level.unwrap_or(old.level);
        let mut versions = match &old.body {
            Body::Versions(versions) => versions.clone(),
            // Its only version so far, and this is to be instead of it
            _ if def.when.is_none() => {
                if !replace {
                    return Err(already(&def, &old));
                }
                self.replacing(index, &def);
                Rc::make_mut(&mut self.world.defs)[index] = Rc::new(def);
                return Ok(index);
            }
            _ if replace => return Err(nothing_to_replace(&def)),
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
            Some(at) if replace => versions[at] = self.keep_def(def),
            Some(at) => return Err(already(&def, &self.world.defs[versions[at]])),
            None if replace => return Err(nothing_to_replace(&def)),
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
    pub fn add_def(&mut self, def: Def, replace: bool) -> Result<usize, String> {
        // Conditions unfolded so far may have used what this replaces
        self.unfolded.clear();
        self.heads.clear();
        self.ordered.clear();
        match self.known_def(&def) {
            Some(index) if replace => {
                self.replacing(index, &def);
                Rc::make_mut(&mut self.world.defs)[index] = Rc::new(def);
                Ok(index)
            }
            Some(index) => {
                Err(already(&def, &self.world.defs[index]))
            }
            None if replace => Err(nothing_to_replace(&def)),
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
