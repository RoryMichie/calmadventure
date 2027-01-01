//! What to say of a statement that can't be read: a word that may have been
//! misspelt, or what could have come where it stopped. Nearly anything can
//! come next in ordinary code, so each guess is tried, by matching the
//! statement again with it made. Those that work are all that is said.
//!
//! This is only for mistakes, so nothing that compiles waits for it.

use crate::matcher::{Matcher, ARTICLES};
use crate::pattern::{char_of, is_word, lower};
use crate::vm::Vm;
use crate::world::*;
use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

/// How many things to say could have come next.
const MOST_SAID: usize = 8;
/// How many guesses of each kind to try.
const MOST_TRIED: usize = 64;
/// Statements longer than this, such as what follows a quote with no end,
/// take too long to match again and again.
const LONGEST: usize = 20_000;

/// What a hole for ordinary code has in it.
pub const VALUE: &str = "a value";
pub const CONDITION: &str = "a condition";
pub const CODE: &str = "some code";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    /// It can be put in as it is.
    Word,
    /// A word that begins a pattern of ordinary code. There are well over a
    /// hundred, so they are better called a value, or whatever it is.
    Opening,
    /// What would go there, described.
    Described,
}

/// Something that could have come where matching stopped.
#[derive(Debug, Clone)]
pub struct Wanted {
    pub text: String,
    pub sort: Sort,
    /// How many words of its pattern had been matched already. The more of
    /// it there is, the likelier it is to be what was meant.
    pub matched: usize,
}

/// How many words of a pattern these are.
fn words(elems: &[Elem]) -> usize {
    elems.iter().filter(|e| matches!(e, Elem::Literal(_) | Elem::Either(_) | Elem::Meta(_))).count()
}

impl Wanted {
    /// Only an article before it is as good as nothing, as that could have
    /// begun a name.
    pub fn word(text: String, before: &[Elem], is_code: bool) -> Wanted {
        let is_article = |text: &[Sym]| ARTICLES.iter().any(|article| chars(article) == text);
        let opens = is_code && before.iter().all(|e| matches!(e, Elem::Space) || matches!(e, Elem::Literal(text) if is_article(text)));
        Wanted { text, sort: if opens { Sort::Opening } else { Sort::Word }, matched: words(before) }
    }

    pub fn described(text: impl Into<String>, before: &[Elem]) -> Wanted {
        Wanted { text: text.into(), sort: Sort::Described, matched: words(before) }
    }
}

/// Where a statement stopped, and how it was being matched.
pub struct Stuck<'a> {
    pub start: usize,
    pub group: &'a Name,
    pub locals: usize,
    pub at: usize,
    /// Whether it could have ended there.
    pub could_end: bool,
}

/// What was said of where a stream stopped, and how many definitions there
/// were then.
pub struct Hinted {
    input: Rc<Vec<Sym>>,
    at: (usize, usize, usize),
    said: String,
}

/// How many letters have to be put in, taken out, changed or swapped with
/// the next to make one word the other.
fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut rows = vec![vec![0; b.len() + 1]; a.len() + 1];
    for i in 0..=a.len() {
        for j in 0..=b.len() {
            rows[i][j] = if i == 0 || j == 0 {
                i + j
            } else {
                let mut least = (rows[i - 1][j] + 1).min(rows[i][j - 1] + 1).min(rows[i - 1][j - 1] + (a[i - 1] != b[j - 1]) as usize);
                if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                    least = least.min(rows[i - 2][j - 2] + 1);
                }
                least
            };
        }
    }
    rows[a.len()][b.len()]
}

/// The words in some text, and the runs of anything else that isn't space.
fn pieces(text: &[Sym]) -> Vec<(usize, String)> {
    let mut found: Vec<(usize, String)> = Vec::new();
    let mut before = None;
    for (at, sym) in text.iter().enumerate() {
        let Some(c) = char_of(lower(*sym)).filter(|c| !c.is_whitespace()) else {
            before = None;
            continue;
        };
        let is_word = is_word(*sym);
        match found.last_mut().filter(|_| before == Some(is_word)) {
            Some((_, piece)) => piece.push(c),
            None => found.push((at, c.to_string())),
        }
        before = Some(is_word);
    }
    found
}

impl Vm {
    /// Every word that means something, in a pattern or a name.
    fn vocabulary(&self, locals: &[Name]) -> BTreeSet<String> {
        let mut found = BTreeSet::new();
        let mut take = |text: &[Sym]| found.extend(pieces(text).into_iter().map(|(_, word)| word).filter(|word| word.starts_with(char::is_alphabetic)));
        for elem in self.world.defs.iter().flat_map(|def| &def.elems) {
            match elem {
                Elem::Literal(text) => take(text),
                Elem::Either(choices) => choices.iter().for_each(|text| take(text)),
                _ => {}
            }
        }
        let names = self.world.names.keys().chain(self.world.plurals.keys()).chain(self.world.aliases.keys()).chain(self.world.verbs.keys());
        names.for_each(|name| take(&chars(name)));
        locals.iter().for_each(|name| take(&chars(name)));
        found
    }

    /// Whether a statement can be read once `text` is put in place of what
    /// is from `from` to `to`, or at least the line that it stopped on can.
    fn works(&mut self, matcher: &Matcher, stuck: &Stuck, end: usize, (from, to): (usize, usize), text: &str) -> bool {
        let text = chars(text);
        let line_end = (stuck.at..end).find(|p| matcher.input[*p] == '\n' as Sym).unwrap_or(end) + text.len() - (to - from);
        let changed = [&matcher.input[..from], &text, &matcher.input[to..end]].concat();
        let mut again = matcher.changed(changed);
        again.within(stuck.start, again.input.len());
        let found = again.group(self, stuck.start, stuck.group, stuck.locals);
        again.fault.is_none() && (again.far.at > line_end || found.iter().any(|reading| again.ends_line(self, reading.end)))
    }

    /// Words that could have been meant by one that means nothing, or by
    /// the one it stopped at.
    fn misspelt(&mut self, matcher: &mut Matcher, stuck: &Stuck, end: usize, common: &HashMap<String, usize>) -> Vec<String> {
        let known = self.vocabulary(matcher.names_in_force(stuck.locals));
        let has_quotes = self.world.groups.contains_key("string");
        let mut quoted = stuck.start;
        let mut tried = 0;
        // The nearest to where it stopped is the likeliest
        let mut suspects = Vec::new();
        for (at, word) in pieces(&matcher.input[stuck.start..end]) {
            let at = at + stuck.start;
            if at > stuck.at {
                break;
            }
            if at < quoted && at != stuck.at {
                continue;
            }
            if word.starts_with(char::is_alphabetic) {
                // "Form" could be meant to be "from", but many short words
                // are only a letter from others
                if !known.contains(&word) || (at == stuck.at && word.len() > 3) {
                    suspects.push((at, word));
                }
            } else if has_quotes {
                quoted = matcher.longest(self, at, "string").unwrap_or(quoted);
            }
        }
        for (at, word) in suspects.into_iter().rev() {
            let length = word.chars().count();
            let most = match length {
                0..=1 => continue,
                2..=7 => 1,
                _ => 2,
            };
            let mut near: Vec<(usize, &String)> = known
                .iter()
                .filter(|other| **other != word && other.chars().count().abs_diff(length) <= most)
                .map(|other| (distance(&word, other), other))
                .filter(|(far, _)| *far <= most)
                .collect();
            near.sort_by_key(|(far, other)| (*far, Reverse(common.get(*other).copied().unwrap_or(0))));
            let mut found: Vec<(usize, String)> = Vec::new();
            for (far, other) in near {
                if tried == MOST_TRIED || found.len() == 3 || found.first().is_some_and(|(least, _)| *least < far) {
                    break;
                }
                tried += 1;
                if self.works(matcher, stuck, end, (at, at + length), other) {
                    found.push((far, other.clone()));
                }
            }
            if !found.is_empty() {
                return found.into_iter().map(|(_, word)| word).collect();
            }
        }
        Vec::new()
    }

    /// What to say about where a statement stopped.
    pub(crate) fn hint(&mut self, matcher: &mut Matcher, stuck: &Stuck, wanted: Vec<Wanted>) -> String {
        if self.quiet {
            return String::new();
        }
        let at = (stuck.start, stuck.at, self.world.defs.len());
        if let Some(known) = self.hinted.as_ref().filter(|known| Rc::ptr_eq(&known.input, &matcher.input) && known.at == at) {
            return known.said.clone();
        }
        let said = self.work_out_hint(matcher, stuck, wanted);
        self.hinted = Some(Hinted { input: matcher.input.clone(), at, said: said.clone() });
        said
    }

    fn work_out_hint(&mut self, matcher: &mut Matcher, stuck: &Stuck, mut wanted: Vec<Wanted>) -> String {
        let end = matcher.statement_end(self, stuck.start, None).max(stuck.at);
        let mut common: HashMap<String, usize> = HashMap::new();
        for (_, piece) in pieces(&matcher.input) {
            *common.entry(piece).or_default() += 1;
        }
        let is_short = end - stuck.start <= LONGEST;
        if is_short {
            let meant = self.misspelt(matcher, stuck, end, &common);
            if !meant.is_empty() {
                let meant: Vec<String> = meant.iter().map(|word| format!("\"{word}\"")).collect();
                return format!("Did you mean {}?", meant.join(", or "));
            }
        }

        let openings = wanted.iter().filter(|w| w.sort == Sort::Opening).count();
        // Where there is nothing at all, that is all there is to say
        if openings > MOST_SAID {
            if stuck.at == stuck.start {
                return "Expected a statement.".into();
            }
            if let Some(whole) = [VALUE, CONDITION, CODE].iter().find(|whole| wanted.iter().any(|w| w.text == **whole)) {
                return format!("Expected {whole}.");
            }
        }
        // By what has been written so far, `is` comes long before `mod`
        let often = |wanted: &Wanted| common.get(&wanted.text).copied().unwrap_or(0);
        // A bracket or the like is everywhere, which says nothing about it
        let familiar = |wanted: &Wanted| if wanted.text.starts_with(char::is_alphabetic) { often(wanted) } else { 0 };
        wanted.sort_by_key(|wanted| (Reverse(wanted.matched), wanted.sort != Sort::Described, Reverse(familiar(wanted))));
        let mut said: Vec<String> = Vec::new();
        if is_short {
            let mut words: Vec<&Wanted> = wanted.iter().filter(|w| w.sort == Sort::Word).collect();
            words.sort_by_key(|w| Reverse((w.matched, often(w))));
            for word in words.into_iter().take(MOST_TRIED) {
                if said.len() < MOST_SAID && self.works(matcher, stuck, end, (stuck.at, stuck.at), &format!(" {} ", word.text)) {
                    said.push(word.text.clone());
                }
            }
        }
        if said.is_empty() {
            let after_article = wanted.iter().any(|w| w.sort == Sort::Opening && w.matched > 0);
            if after_article || openings > MOST_SAID {
                // What has nothing before it is only some of what can begin one
                wanted.retain(|w| w.sort != Sort::Opening && w.matched > 0);
                if after_article {
                    wanted.insert(0, Wanted::described("a name", &[]));
                } else if wanted.is_empty() {
                    wanted.push(Wanted::described("something else", &[]));
                }
            }
            said = wanted.into_iter().map(|w| w.text).collect();
        }
        if stuck.could_end {
            said.insert(0, "the end of the line".into());
        }
        said.truncate(MOST_SAID);
        said.iter_mut().filter(|text| *text == ",").for_each(|text| *text = "a comma".into());
        format!("Expected {}.", said.join(", or "))
    }
}

#[test]
fn words_are_as_far_apart_as_they_look() {
    for (a, b, far) in [("lamp", "lamp", 0), ("lmap", "lamp", 1), ("lam", "lamp", 1), ("iz", "is", 1), ("lump", "lamp", 1), ("", "ab", 2), ("kitten", "sitting", 3)] {
        assert_eq!(distance(a, b), far, "{a} {b}");
    }
}
