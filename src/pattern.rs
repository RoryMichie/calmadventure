//! Reading the head of a `def`, or the quoted pattern of a command, into
//! elements to match.

use crate::world::*;

pub fn char_of(sym: Sym) -> Option<char> {
    if sym < 0 { None } else { char::from_u32(sym as u32) }
}

pub fn lower(sym: Sym) -> Sym {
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

/// The names of the holes in a pattern written with square brackets.
pub fn hole_names(text: &str) -> Vec<Name> {
    let text = chars(text);
    (0..text.len()).filter_map(|at| hole_at(&text, at, '[', ']')).map(|(name, _, _)| name.into()).collect()
}

pub fn parse_kind(text: &str) -> Result<Kind, String> {
    let lowered = text.to_lowercase();
    if lowered.starts_with("raw except ") {
        return Ok(Kind::RawExcept(chars(&text["raw except ".len()..])));
    }
    let mut words: Vec<&str> = lowered.split_whitespace().collect();
    let mut knowing = None;
    if let Some(at) = words.iter().position(|w| *w == "knowing") {
        knowing = Some(words[at + 1..].join(" ").into());
        words.truncate(at);
    }
    let mut take = |word: &str| {
        let found = words.first() == Some(&word);
        if found {
            words.remove(0);
        }
        found
    };
    let mut unrun = take("unrun");
    let private = take("private");
    let kept = take("kept");
    let past = take("past");
    let becoming = take("becoming");
    let its = take("its");
    let whose = take("whose");
    let denied = take("denied");
    let binding = if take("loose") {
        Binding::Loose
    } else if take("tight") {
        Binding::Tight
    } else if take("closed") {
        Binding::Closed
    } else {
        Binding::Any
    };
    let many = take("many");
    let each = take("each");
    let mut question = false;
    let group = match words[..] {
        [] => "phrase",
        ["code"] => {
            unrun = true;
            "phrase"
        }
        ["question"] => {
            question = true;
            "phrase"
        }
        [one] => one,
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
        "symbol" => Kind::Symbol,
        "verb" => Kind::Verb,
        "memory" => Kind::Memory,
        "naming" => Kind::Naming,
        "doing" => Kind::Doing,
        "does" => Kind::Does,
        "do" => Kind::Do,
        "done" => Kind::Done,
        "quality" => Kind::Quality,
        _ => Kind::Group { group: group.into(), unrun, binding, many, knowing, private, its, becoming, past, whose, denied, kept, question, each },
    })
}

/// Read a pattern. One the player's words are matched against has its
/// holes in square brackets, and may give alternatives with a slash.
pub fn parse_pattern(text: &[Sym], for_player: bool) -> Result<Vec<Elem>, String> {
    let (open, close) = if for_player { ('[', ']') } else { ('(', ')') };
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
            let kind = parse_kind(&kind)?;
            let is_each = |kind: &Kind| matches!(kind, Kind::Group { each: true, .. });
            if is_each(&kind) {
                if !for_player {
                    return Err("only a hole in something typed can say each".into());
                }
                if elems.iter().any(|e| matches!(e, Elem::Hole { kind, .. } if is_each(kind))) {
                    return Err("only one hole can say each".into());
                }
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
                && hole_at(text, at, open, close).is_none()
            {
                at += 1;
            }
            let word: Vec<Sym> = text[start..at].iter().map(|c| lower(*c)).collect();
            let choices: Vec<Vec<Sym>> = word.split(|c| *c == '/' as Sym).map(|w| w.to_vec()).collect();
            if for_player && choices.len() > 1 && choices.iter().all(|w| !w.is_empty()) {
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

/// Read a level: a letter, or a little after or before one, as in b1 and
/// b-1.
pub fn parse_level(text: &str) -> Result<Level, String> {
    let wrong = || format!("\"{text}\" is not a level; one is a letter, like b, or up to 9 after or before it, like b1 or b-1");
    let first = text.bytes().next().filter(u8::is_ascii_lowercase).ok_or_else(wrong)?;
    let (digits, sign) = match text[1..].strip_prefix('-') {
        Some(rest) => (rest, -1),
        None => (&text[1..], 1),
    };
    let offset = match digits.as_bytes() {
        [] if sign == 1 => 0,
        [digit @ b'1'..=b'9'] => (digit - b'0') as Level,
        _ => return Err(wrong()),
    };
    Ok(letter(first) + sign * offset)
}

/// When a pattern groups if it doesn't say: late with a phrase at either
/// edge, and as soon as a name when closed at both.
pub fn default_level(elems: &[Elem]) -> Level {
    let open = |e: Option<&Elem>| matches!(e, Some(Elem::Hole { kind: Kind::Group { .. }, .. }));
    if open(elems.first()) || open(elems.last()) { OPEN } else { CLOSED }
}

/// When a routine groups, which it can't say: tightly, so that `twice 5 - 1`
/// is 9. One like `(x) is heavy` goes where any `is` does.
pub fn routine_level(elems: &[Elem]) -> Level {
    let hole = |e: Option<&Elem>| matches!(e, Some(Elem::Hole { .. }));
    let is = |e: &Elem| matches!(e, Elem::Literal(text) if [chars("is"), chars("are")].contains(text));
    match (hole(elems.first()), hole(elems.last())) {
        (true, _) if elems.iter().any(is) => ASKING,
        (true, _) => JOINING,
        (false, true) => ROUTINE,
        (false, false) => CLOSED,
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
