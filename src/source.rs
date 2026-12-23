//! Reading source: turning a file into a stream, `def`, and the two
//! passes. The first pass takes in every definition and declared name, so
//! that ordinary patterns and names can be used before the line that makes
//! them. The second runs the statements in order. A definition that
//! changes how text is divided up (`blank`, `skim`) counts from the next
//! line, since finding the lines depends on it.

use crate::matcher::*;
use crate::pattern::*;
use crate::vm::{Signal, Vm};
use crate::world::*;
use std::path::Path;
use std::rc::Rc;

/// `use` and comments, without which a story couldn't ask for the rest.
const BOOT: &str = include_str!("../stdlib/boot.cai");

/// The standard library, carried in the program.
const LIBRARY: &[(&str, &str)] = &[
    ("stdlib.cai", include_str!("../stdlib/stdlib.cai")),
    ("kernel.cai", include_str!("../stdlib/kernel.cai")),
    ("world.cai", include_str!("../stdlib/world.cai")),
    ("descriptions.cai", include_str!("../stdlib/descriptions.cai")),
    ("actions.cai", include_str!("../stdlib/actions.cai")),
    ("parser.cai", include_str!("../stdlib/parser.cai")),
    ("numbers.cai", include_str!("../stdlib/numbers.cai")),
    ("verbs.cai", include_str!("../stdlib/verbs.cai")),
];

const FILE_LIMIT: usize = 20;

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
        self.run_source(BOOT, "boot.cai");
        self.run_source(text, name);
        self.world.story = self.world.seen.iter().fold(0xcbf2_9ce4_8422_2325, |hash: u64, file| (hash ^ file).wrapping_mul(0x0000_0100_0000_01b3));
        // Bodies are matched as they are wanted, so match the rest now to
        // find their mistakes
        for index in 0..self.world.defs.len() {
            if matches!(self.world.defs[index].body, Body::Source { .. }) {
                if let Err(message) = self.compiled(index) {
                    self.errors.push(message);
                }
            }
        }
        let mut errors: Vec<String> = Vec::new();
        for error in std::mem::take(&mut self.errors) {
            if !errors.contains(&error) {
                errors.push(error);
            }
        }
        if errors.is_empty() { Ok(()) } else { Err(errors) }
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
        let path = self.dir.join(file);
        let base = Path::new(file).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let (text, dir) = match std::fs::read_to_string(&path) {
            Ok(text) => (text, path.parent().map(Path::to_path_buf).unwrap_or_default()),
            Err(_) => match LIBRARY.iter().find(|(name, _)| name.eq_ignore_ascii_case(file)) {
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
        let mut pos = 0;
        loop {
            let mut matcher = Matcher::new(input.clone(), Vec::new());
            pos = matcher.skip_lines(self, pos);
            if pos >= input.len() {
                break;
            }
            match self.definition(&mut matcher, pos, file, line_of(pos)) {
                Some(Ok(end)) => {
                    pos = end;
                    continue;
                }
                Some(Err(message)) => {
                    self.errors.push(format!("{file}:{}: {message}", line_of(pos)));
                    pos = matcher.skim_line(self, pos, None);
                    continue;
                }
                None => {}
            }
            let found = matcher.group(self, pos, &"declaration".into(), 0);
            if let Some(reading) = best(pos, &found) {
                if let Err(signal) = self.eval(&reading.node, &None) {
                    self.report(file, line_of(pos), signal);
                }
            }
            statements.push(pos);
            pos = Matcher::new(input.clone(), Vec::new()).skim_line(self, pos, None);
        }
        for start in statements {
            if self.errors.len() - already >= FILE_LIMIT {
                self.errors.push(format!("{file}: and perhaps more; I stopped after {FILE_LIMIT}"));
                break;
            }
            let mut matcher = Matcher::new(input.clone(), Vec::new());
            match self.whole(&mut matcher, start, &"phrase".into(), 0, file, 1) {
                Err(message) => self.errors.push(message),
                Ok(node) => {
                    if let Err(signal) = self.eval(&node, &None) {
                        self.report(file, line_of(start), signal);
                    }
                }
            }
        }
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
        let has_quotes = self.world.groups.contains_key("verbatim");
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
            let quoted = if has_quotes { matcher.longest(self, pos, "verbatim") } else { None };
            let end = quoted.filter(|e| *e > pos).unwrap_or(pos + 1);
            for sym in &input[pos..end] {
                feed(if quoted.is_some() { *sym } else { lower(*sym) });
            }
            pos = end;
        }
        hash
    }

    // def

    /// Take in the definition at `pos`, if there is one. Gives where it
    /// ends.
    fn definition(&mut self, matcher: &mut Matcher, pos: usize, file: &str, line: usize) -> Option<Result<usize, String>> {
        let input = matcher.input.clone();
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
        let mut scope = None;

        // `in group at level:` or `scope`
        let intro_end = (at..line_end).find(|p| input[*p] == ':' as Sym || input[*p] == '(' as Sym || input[*p] < 0);
        let intro: String = input[at..intro_end.unwrap_or(line_end)].iter().filter_map(|c| char_of(*c)).collect::<String>().to_lowercase();
        let words: Vec<&str> = intro.split_whitespace().collect();
        if words.first() == Some(&"scope") {
            scope = words.get(1).map(|w| Name::from(*w));
            at += "scope ".len();
        } else if intro_end.is_some_and(|p| input[p] == ':' as Sym) {
            let known = match words[..] {
                ["in", name] => {
                    group = name.into();
                    true
                }
                ["at", written] => {
                    level = Some(parse_level(written)?);
                    true
                }
                ["in", name, "at", written] => {
                    group = name.into();
                    level = Some(parse_level(written)?);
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

        // The head runs to ` = `, or to a brace that isn't part of it
        let mut p = at;
        let mut provided = None;
        let (head_end, body_start, tail) = loop {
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
                if provided.is_none() && input[p..].starts_with(&chars(" provided ")) {
                    provided = Some(p);
                }
                p += 1;
            }
        };
        let end = matcher.skim_line(self, body_start, None);
        let elems = parse_pattern(&input[at..provided.unwrap_or(head_end)], false)?;
        let mut holes: Vec<&Name> = Vec::new();
        for elem in &elems {
            if let Elem::Hole { name, .. } = elem {
                if holes.contains(&name) {
                    return Err(format!("two holes are called {name}"));
                }
                holes.push(name);
            }
        }
        // The guard counts as part of the head, so one pattern can be
        // defined several times with different ones
        let body = |from: usize, to: usize, group: &str| Body::Source { text: Rc::new(input[from..to].to_vec()), line, group: group.into() };
        let mut def = Def {
            group: if scope.is_some() { "scope".into() } else { group },
            level: level.unwrap_or_else(|| default_level(&elems)),
            head: show(&self.world, &input[at..head_end]).split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase(),
            elems,
            guard: None,
            body: body(body_start, end, if tail { "tail" } else { "phrase" }),
            file: file.into(),
            line,
            compiled: Default::default(),
        };
        if let Some(from) = provided {
            let guard = Def {
                group: "guard".into(),
                head: format!("in {}: {}", def.group, def.head),
                body: body(from + " provided ".len(), head_end, "condition"),
                compiled: Default::default(),
                ..def.clone()
            };
            def.guard = Some(self.add_def(guard, replace)?);
        }
        let index = self.add_def(def, replace)?;
        if let Some(name) = scope {
            Rc::make_mut(&mut self.world.scopes).insert(name, index);
        }
        Ok(end)
    }

    /// Add a pattern. One with the same head in the same group is a clash,
    /// or gives way in place, so that everything already using it follows.
    pub fn add_def(&mut self, def: Def, replace: bool) -> Result<usize, String> {
        // Conditions unfolded so far may have used what this replaces
        self.unfolded.clear();
        let group = Rc::make_mut(&mut self.world.groups).entry(def.group.clone()).or_default();
        let old = group.iter().copied().find(|i| self.world.defs[*i].head == def.head);
        match old {
            Some(index) if replace => {
                Rc::make_mut(&mut self.world.defs)[index] = Rc::new(def);
                Ok(index)
            }
            Some(index) => {
                let old = &self.world.defs[index];
                Err(format!("\"{}\" is already defined at {}:{}; write \"replace def\" to take its place", def.head, old.file, old.line))
            }
            None => {
                let index = self.world.defs.len();
                group.push(index);
                Rc::make_mut(&mut self.world.defs).push(Rc::new(def));
                Ok(index)
            }
        }
    }
}
