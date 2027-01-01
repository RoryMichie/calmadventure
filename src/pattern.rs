//! Reading the head of a `def`, or the quoted pattern of a command, into
//! elements to match.

use crate::world::*;

pub fn char_of(sym: Sym) -> Option<char> {
    if sym < 0 { None } else { char::from_u32(sym as u32) }
}

pub fn lower(sym: Sym) -> Sym {
    if (0..128).contains(&sym) {
        return (sym as u8).to_ascii_lowercase() as Sym;
    }
    match char_of(sym) {
        Some(c) => c.to_lowercase().next().unwrap_or(c) as Sym,
        None => sym,
    }
}

pub fn is_word(sym: Sym) -> bool {
    char_of(sym).is_some_and(|c| c.is_alphanumeric() || c == '_')
}

pub fn is_blank(sym: Sym) -> bool {
    matches!(char_of(sym), Some(' ' | '\t' | '\r'))
}

/// A hole starting at `at`, if there is one: its name, its kind as
/// written, and where it ends.
pub fn hole_at(text: &[Sym], at: usize, open: char, close: char) -> Option<(String, String, usize)> {
    if text.get(at).copied() != Some(open as Sym) || !text.get(at + 1).is_some_and(|c| is_word(*c)) {
        return None;
    }
    let end = at + text[at..].iter().position(|c| *c == close as Sym)?;
    if text[at..end].iter().any(|c| *c < 0) {
        return None;
    }
    let inside: String = text[at + 1..end].iter().filter_map(|c| char_of(*c)).collect();
    let (name, kind) = inside.split_once(':').unwrap_or((&inside, ""));
    if !name.chars().all(|c| c.is_alphanumeric() || c == ' ' || c == '-' || c == '_') {
        return None;
    }
    Some((name.trim().to_lowercase(), kind.trim().to_string(), end + 1))
}

/// The pattern of a `def` as `@define` takes it, with its holes in square
/// brackets. A square bracket that is only itself is written `\[`.
pub fn squared(text: &[Sym]) -> Result<Vec<Sym>, String> {
    let mut out = Vec::with_capacity(text.len());
    let mut at = 0;
    while at < text.len() {
        if let Some((name, kind, end)) = hole_at(text, at, '(', ')') {
            if kind.contains(']') {
                return Err(format!("({name}: {kind}) has a ] in it, which only a def outside any block can have"));
            }
            out.push('[' as Sym);
            out.extend(&text[at + 1..end - 1]);
            out.push(']' as Sym);
            at = end;
            continue;
        }
        if text[at] == '[' as Sym {
            out.push('\\' as Sym);
        }
        out.push(text[at]);
        at += 1;
    }
    Ok(out)
}

/// The same the other way, so that a pattern is known by one head however it
/// was written.
pub fn rounded(text: &[Sym]) -> Vec<Sym> {
    let mut out = Vec::with_capacity(text.len());
    let mut at = 0;
    while at < text.len() {
        if text[at] == '\\' as Sym && text.get(at + 1) == Some(&('[' as Sym)) {
            at += 1;
        } else if let Some((_, _, end)) = hole_at(text, at, '[', ']') {
            out.push('(' as Sym);
            out.extend(&text[at + 1..end - 1]);
            out.push(')' as Sym);
            at = end;
            continue;
        }
        out.push(text[at]);
        at += 1;
    }
    out
}

/// The names of the holes in a pattern written with square brackets.
pub fn hole_names(text: &str) -> Vec<Name> {
    let text = chars(text);
    (0..text.len()).filter_map(|at| hole_at(&text, at, '[', ']')).map(|(name, _, _)| name.into()).collect()
}

pub fn parse_kind(text: &str, levels: &Levels) -> Result<Kind, String> {
    let lowered = text.to_lowercase();
    if lowered.starts_with("raw except ") {
        return Ok(Kind::RawExcept(chars(&text["raw except ".len()..])));
    }
    let mut words: Vec<&str> = lowered.split_whitespace().collect();
    let mut knowing = None;
    if let Some(at) = words.iter().position(|w| *w == "using") {
        knowing = Some(words[at + 1..].join(" ").into());
        words.truncate(at);
    }
    let binding = match words[..] {
        [.., "up", "to", level] => {
            words.truncate(words.len() - 3);
            Binding::UpTo(parse_level(level, levels)?)
        }
        [.., "after", level] => {
            words.truncate(words.len() - 2);
            Binding::After(parse_level(level, levels)?)
        }
        _ => Binding::Any,
    };
    let mut take = |word: &str| {
        let found = words.first() == Some(&word);
        if found {
            words.remove(0);
        }
        found
    };
    let mut unrun = take("closure");
    let once = take("once");
    let returning = take("returning");
    let private = take("private");
    let kept = take("kept");
    let past = take("past");
    let becoming = take("becoming");
    let its = take("its");
    let whose = take("whose");
    let denied = take("denied");
    let many = take("many");
    let each = take("each");
    let mut wants = if take("about") { Wants::AboutIt } else { Wants::Anything };
    let mut question = false;
    let group = match words[..] {
        [] => "phrase",
        ["list"] => {
            wants = Wants::List;
            "phrase"
        }
        ["object"] => {
            wants = Wants::Object;
            "phrase"
        }
        ["value"] => {
            wants = Wants::Value;
            "phrase"
        }
        // As in `private closure`
        ["closure"] => {
            unrun = true;
            "phrase"
        }
        ["question"] => {
            question = true;
            "phrase"
        }
        [one] => one,
        // One that takes in all it can, as a question does
        [one, "question"] => {
            question = true;
            one
        }
        _ => return Err(format!("\"{text}\" is not a kind of hole")),
    };
    Ok(match group {
        "word" => Kind::Word,
        "digits" => Kind::Digits,
        "fresh" => Kind::Fresh,
        "local" => Kind::Local,
        "raw" => Kind::Raw,
        "rest" => Kind::Rest,
        "line" => Kind::Line,
        "block" => Kind::Block,
        "declarations" => Kind::Declarations,
        "variable" => Kind::Variable,
        "property" => Kind::Property,
        "prefixed" => Kind::Prefixed,
        "class" => Kind::Class,
        "symbol" => Kind::Symbol,
        "verb" => Kind::Verb,
        "memory" => Kind::Memory,
        "exit" => Kind::Exit,
        "naming" => Kind::Naming,
        "doing" => Kind::Doing,
        "does" => Kind::Does,
        "do" => Kind::Do,
        "done" => Kind::Done,
        "quality" => Kind::Quality,
        _ => Kind::Group { group: group.into(), unrun, binding, many, knowing, private, its, becoming, past, whose, denied, kept, once, returning, question, each, wants },
    })
}

/// Read a pattern. A word can have alternatives, with slashes between them;
/// `\/` is a slash. One from a quote has its holes in square brackets, and
/// `\[` is a bracket.
pub fn parse_pattern(text: &[Sym], quoted: bool, levels: &Levels) -> Result<Vec<Elem>, String> {
    let (open, close) = if quoted { ('[', ']') } else { ('(', ')') };
    let mut elems: Vec<Elem> = Vec::new();
    let mut at = 0;
    while at < text.len() {
        let sym = text[at];
        if sym < 0 {
            elems.push(Elem::Meta(sym));
            at += 1;
        } else if is_blank(sym) || sym == '\n' as Sym {
            if elems.last() != Some(&Elem::Space) {
                elems.push(Elem::Space);
            }
            at += 1;
        } else if let Some((name, kind, end)) = hole_at(text, at, open, close) {
            let kind = parse_kind(&kind, levels)?;
            let is_each = |kind: &Kind| matches!(kind, Kind::Group { each: true, .. });
            if is_each(&kind) && elems.iter().any(|e| matches!(e, Elem::Hole { kind, .. } if is_each(kind))) {
                return Err("only one hole can say each".into());
            }
            elems.push(Elem::Hole { name: name.into(), kind });
            at = end;
        } else {
            let start = at;
            at += 1;
            while at < text.len()
                && text[at] >= 0
                && !is_blank(text[at])
                && text[at] != '\n' as Sym
                && (hole_at(text, at, open, close).is_none() || (quoted && text[at - 1] == '\\' as Sym))
            {
                at += 1;
            }
            // A slash or an equals sign that is only itself has a backslash
            let slash = '/' as Sym;
            let equals = '=' as Sym;
            let mut word: Vec<Sym> = Vec::new();
            let mut choices: Vec<Vec<Sym>> = vec![Vec::new()];
            let mut written = text[start..at].iter().map(|c| lower(*c)).peekable();
            while let Some(sym) = written.next() {
                let after = if sym == '\\' as Sym { written.next_if(|s| *s == slash || *s == equals || (quoted && *s == '[' as Sym)) } else { None };
                let escaped = after.is_some();
                let sym = after.unwrap_or(sym);
                word.push(sym);
                if sym == slash && !escaped {
                    choices.push(Vec::new());
                } else if let Some(choice) = choices.last_mut() {
                    choice.push(sym);
                }
            }
            if choices.len() > 1 && choices.iter().all(|w| !w.is_empty()) {
                elems.push(Elem::Either(choices));
            } else {
                elems.push(Elem::Literal(word));
            }
        }
    }
    while elems.last() == Some(&Elem::Space) {
        elems.pop();
    }
    if elems.first() == Some(&Elem::Space) {
        elems.remove(0);
    }
    if elems.is_empty() {
        return Err("a pattern can't be empty".into());
    }
    Ok(elems)
}

/// All the levels there are, the tightest first.
fn in_order(added: &Levels) -> Vec<(Level, &str)> {
    let known = LEVELS.iter().filter_map(|name| Some((level_named(name, added)?, *name)));
    let mut all: Vec<(Level, &str)> = known.chain(added.iter().map(|(name, level)| (*level, name.as_str()))).collect();
    all.sort_unstable();
    all
}

/// Read the name of a level.
pub fn parse_level(text: &str, added: &Levels) -> Result<Level, String> {
    level_named(text, added).ok_or_else(|| {
        let names: Vec<&str> = in_order(added).into_iter().map(|(_, name)| name).collect();
        format!("\"{text}\" is not a level; from the tightest, they are {}", names.join(", "))
    })
}

/// Read a line that adds a level, if this is one: `level power is before
/// multiplicative`. Gives its name, and where it goes.
pub fn new_level(line: &str, added: &Levels) -> Option<Result<(String, Level), String>> {
    let line = line.split("//").next().unwrap_or(line).to_lowercase();
    let words: Vec<&str> = line.split_whitespace().collect();
    let ["level", name, "is", side @ ("before" | "after"), other] = words[..] else { return None };
    if level_named(name, added).is_some() {
        return Some(Err(format!("there is already a level called {name}")));
    }
    let beside = match parse_level(other, added) {
        Ok(level) => level,
        Err(message) => return Some(Err(message)),
    };
    let all = in_order(added);
    let next = if side == "after" {
        all.iter().map(|(level, _)| *level).find(|level| *level > beside)
    } else {
        all.iter().map(|(level, _)| *level).rfind(|level| *level < beside)
    };
    let Some(next) = next else { return Some(Err(format!("nothing can group {side} {other}"))) };
    // The hole after an infix takes only what is one less, so the space
    // between two has to be more than that
    let between = beside + (next - beside) / 2;
    if (next - beside).abs() < 4 {
        return Some(Err(format!("there is no more room {side} {other}")));
    }
    Some(Ok((name.to_string(), between)))
}

/// Whether there is a hole at an edge that could go on taking more.
fn is_open(edge: Option<&Elem>) -> bool {
    matches!(edge, Some(Elem::Hole { kind: Kind::Group { .. }, .. }))
}

/// When a pattern in a group other than `phrase` groups, if it doesn't say:
/// late if it is open at either edge, and as soon as a name if not.
pub fn group_level(elems: &[Elem]) -> Level {
    if is_open(elems.first()) || is_open(elems.last()) { STATEMENT } else { PRIMARY }
}

/// When a pattern for code groups, if it doesn't say: tightly, so that
/// `twice 5 - 1` is 9. One like `(x) is heavy` or `the kettle is hot` goes
/// where any `is` does.
pub fn code_level(elems: &[Elem]) -> Level {
    let is = |e: &Elem| matches!(e, Elem::Literal(text) if [chars("is"), chars("are")].contains(text));
    match (is_open(elems.first()), is_open(elems.last())) {
        _ if elems.iter().any(is) => COMPARISON,
        (true, _) => INFIX,
        (false, true) => CALL_LEVEL,
        (false, false) => PRIMARY,
    }
}

/// A pattern whatever its holes are called.
pub fn shape(elems: &[Elem]) -> Vec<Elem> {
    let blank = |e: &Elem| match e {
        Elem::Hole { kind, .. } => Elem::Hole { name: "".into(), kind: kind.clone() },
        other => other.clone(),
    };
    elems.iter().map(blank).collect()
}

/// The names of a pattern's holes, in order.
pub fn holes(elems: &[Elem]) -> impl Iterator<Item = &Name> {
    elems.iter().filter_map(|e| if let Elem::Hole { name, .. } = e { Some(name) } else { None })
}
