//! What the VM knows of English: -ing forms, lists, and articles.

pub use crate::article::indefinite;
use std::collections::BTreeMap;

/// Bases whose -ing form the rules below get wrong.
const IRREGULAR: &[(&str, &str)] = &[
    ("begin", "beginning"),
    ("forget", "forgetting"),
    ("permit", "permitting"),
    ("admit", "admitting"),
    ("refer", "referring"),
    ("unzip", "unzipping"),
    ("unwrap", "unwrapping"),
    ("unplug", "unplugging"),
    ("singe", "singeing"),
    ("quiz", "quizzing"),
    ("panic", "panicking"),
];

/// The -ing form of a verb: prepare, preparing. Only this direction is
/// ever worked out, since going back is guesswork.
pub fn gerund(base: &str) -> String {
    let base = base.to_lowercase();
    if let Some((_, form)) = IRREGULAR.iter().find(|(b, _)| *b == base) {
        return form.to_string();
    }
    let vowel = |c: char| "aeiou".contains(c);
    let letters: Vec<char> = base.chars().collect();
    let n = letters.len();
    if let Some(stem) = base.strip_suffix("ie") {
        return format!("{stem}ying");
    }
    if n > 2 && letters[n - 1] == 'e' && !"eoy".contains(letters[n - 2]) {
        return format!("{}ing", &base[..base.len() - 1]);
    }
    let mut groups = 0;
    for i in 0..n {
        // The u of qu is not a vowel here, so quit doubles
        let sounded = |i: usize| vowel(letters[i]) && !(letters[i] == 'u' && i > 0 && letters[i - 1] == 'q');
        if sounded(i) && (i == 0 || !sounded(i - 1)) {
            groups += 1;
        }
    }
    let doubles = n >= 3
        && groups == 1
        && !vowel(letters[n - 1])
        && !"wxy".contains(letters[n - 1])
        && vowel(letters[n - 2])
        && (!vowel(letters[n - 3]) || (n >= 4 && letters[n - 3] == 'u' && letters[n - 4] == 'q'));
    if doubles {
        return format!("{base}{}ing", letters[n - 1]);
    }
    format!("{base}ing")
}

/// What `takes` or `carries` could be the -s form of. Which it is depends
/// on what verbs there are.
pub fn bases(third: &str) -> Vec<String> {
    let mut found = Vec::new();
    if let Some(stem) = third.strip_suffix("ies") {
        found.push(format!("{stem}y"));
    }
    if let Some(stem) = third.strip_suffix("es") {
        found.push(stem.to_string());
    }
    if let Some(stem) = third.strip_suffix('s') {
        found.push(stem.to_string());
    }
    found.retain(|base| !base.is_empty());
    found
}

/// What follows "has" for verbs that don't just add -ed.
const PARTICIPLES: &[(&str, &str)] = &[
    ("taken", "take"), ("given", "give"), ("gone", "go"), ("eaten", "eat"), ("put", "put"), ("won", "win"), ("lost", "lose"),
    ("said", "say"), ("told", "tell"), ("read", "read"), ("seen", "see"), ("heard", "hear"), ("felt", "feel"), ("found", "find"),
    ("lit", "light"), ("burnt", "burn"), ("broken", "break"), ("cut", "cut"), ("torn", "tear"), ("worn", "wear"), ("thrown", "throw"),
    ("hit", "hit"), ("struck", "strike"), ("shot", "shoot"), ("fought", "fight"), ("hidden", "hide"), ("dug", "dig"), ("hung", "hang"),
    ("held", "hold"), ("kept", "keep"), ("left", "leave"), ("let", "let"), ("met", "meet"), ("made", "make"), ("built", "build"),
    ("bought", "buy"), ("sold", "sell"), ("paid", "pay"), ("stolen", "steal"), ("caught", "catch"), ("brought", "bring"), ("sent", "send"),
    ("shut", "shut"), ("set", "set"), ("sat", "sit"), ("stood", "stand"), ("lain", "lie"), ("slept", "sleep"), ("woken", "wake"),
    ("run", "run"), ("ridden", "ride"), ("driven", "drive"), ("flown", "fly"), ("swum", "swim"), ("fallen", "fall"), ("risen", "rise"),
    ("drunk", "drink"), ("fed", "feed"), ("known", "know"), ("thought", "think"), ("understood", "understand"), ("taught", "teach"),
    ("written", "write"), ("drawn", "draw"), ("sung", "sing"), ("spoken", "speak"), ("sworn", "swear"), ("shown", "show"),
    ("forgotten", "forget"), ("forgiven", "forgive"), ("chosen", "choose"), ("begun", "begin"), ("done", "do"), ("bent", "bend"),
    ("bound", "bind"), ("wound", "wind"), ("ground", "grind"), ("spun", "spin"), ("stuck", "stick"), ("swept", "sweep"), ("wept", "weep"),
    ("beaten", "beat"), ("bitten", "bite"), ("blown", "blow"), ("frozen", "freeze"), ("shaken", "shake"), ("undone", "undo"),
];

/// The -ing forms that `taken` or `dropped` could go with.
pub fn gerunds_of_participle(word: &str) -> Vec<String> {
    let mut found: Vec<String> = PARTICIPLES.iter().filter(|(p, _)| *p == word).map(|(_, base)| gerund(base)).collect();
    if let Some(stem) = word.strip_suffix("ied") {
        found.push(format!("{stem}ying"));
    }
    if let Some(stem) = word.strip_suffix("ed") {
        // The letter doubled or dropped in one is so in the other
        found.push(format!("{stem}ing"));
    }
    found
}

/// Verbs whose two present forms don't just differ by an s: with they, and
/// with she.
const VERB_PAIRS: &[(&str, &str)] = &[
    ("are", "is"), ("were", "was"), ("have", "has"), ("do", "does"), ("go", "goes"),
    ("aren't", "isn't"), ("weren't", "wasn't"), ("haven't", "hasn't"), ("don't", "doesn't"),
    ("die", "dies"), ("lie", "lies"), ("tie", "ties"), ("untie", "unties"), ("vie", "vies"),
    ("ache", "aches"), ("focus", "focuses"), ("quiz", "quizzes"),
    ("tiptoe", "tiptoes"), ("toe", "toes"), ("hoe", "hoes"), ("shoe", "shoes"), ("canoe", "canoes"),
    // What is left of are and have in they're and they've
    ("'re", "'s"), ("'ve", "'s"),
];

/// How many of those, from the first, could only be verbs in either form.
const SURE_PAIRS: usize = 10;

/// Verbs that are the same for anyone.
const SAME_FOR_ALL: &[&str] = &[
    "can", "could", "will", "would", "shall", "should", "may", "might", "must", "had", "did", "can't", "cannot", "couldn't", "won't",
    "wouldn't", "shouldn't", "mustn't", "hadn't", "didn't", "'ll", "'d",
];

/// Adverbs that don't end in ly, or are too short to be known by it.
const ADVERBS: &[&str] = &[
    "always", "never", "often", "also", "still", "just", "now", "then", "almost", "soon", "only", "even", "already", "sometimes", "seldom",
    "either", "neither",
];

/// Verbs that end as adverbs do.
const LY_VERBS: &[&str] = &[
    "reply", "apply", "reapply", "misapply", "supply", "resupply", "multiply", "comply", "imply", "rally", "tally", "dally", "bully", "sully",
];

/// Words that can come between who does something and the verb.
fn is_adverb(word: &str) -> bool {
    ADVERBS.contains(&word) || (word.len() > 4 && word.ends_with("ly") && !LY_VERBS.contains(&word))
}

/// What comes before the verb, the verb, and what comes after it.
fn split_verb(words: &str) -> (&str, &str, &str) {
    let mut from = 0;
    loop {
        let rest = &words[from..];
        let end = rest.find(' ').map_or(words.len(), |at| from + at);
        if end == words.len() || !is_adverb(&words[from..end].to_lowercase()) {
            return (&words[..from], &words[from..end], &words[end..]);
        }
        from = end + 1;
    }
}

/// Whether a verb is as it is with she: takes, is.
fn is_singular(verb: &str) -> bool {
    VERB_PAIRS.iter().any(|(_, singular)| *singular == verb)
        || (verb.len() > 2 && verb.ends_with('s') && !["ss", "us", "as", "is"].iter().any(|end| verb.ends_with(end)))
}

/// The word that would be the verb, if these words begin with one, and whether
/// it is sure to be, as takes and are would be. Take could be any word.
pub fn verb_in(words: &str) -> Option<(String, bool)> {
    let verb = split_verb(words).1.to_lowercase();
    if !verb.starts_with(char::is_alphabetic) || !verb.chars().all(|c| c.is_alphabetic() || c == '\'' || c == '-') {
        return None;
    }
    let sure = is_singular(&verb) || SAME_FOR_ALL.contains(&verb.as_str()) || VERB_PAIRS[..SURE_PAIRS].iter().any(|(plural, _)| *plural == verb);
    Some((verb, sure))
}

/// Words beginning with a verb in the present, in either form, as they are
/// with she: put on, puts on.
pub fn singular_verb(words: &str) -> String {
    let (before, verb, after) = split_verb(words);
    let lower = verb.to_lowercase();
    if is_singular(&lower) || SAME_FOR_ALL.contains(&lower.as_str()) {
        return words.to_string();
    }
    let changed = VERB_PAIRS.iter().find(|(plural, _)| *plural == lower).map(|(_, singular)| singular.to_string());
    let changed = changed.unwrap_or_else(|| {
        let mut last = lower.chars().rev();
        let (end, before_end) = (last.next(), last.next());
        let vowel = before_end.is_some_and(|c| "aeiou".contains(c));
        match end {
            Some('y') if !vowel => format!("{}ies", &lower[..lower.len() - 1]),
            Some('o') if !vowel => format!("{lower}es"),
            _ if ["s", "x", "z", "ch", "sh"].iter().any(|e| lower.ends_with(e)) => format!("{lower}es"),
            _ => format!("{lower}s"),
        }
    });
    format!("{before}{changed}{after}")
}

/// The same with they, or with you: puts on, put on.
pub fn plural_verb(words: &str) -> String {
    let (before, verb, after) = split_verb(words);
    let lower = verb.to_lowercase();
    if !is_singular(&lower) {
        return words.to_string();
    }
    let changed = VERB_PAIRS.iter().find(|(_, singular)| *singular == lower).map(|(plural, _)| plural.to_string());
    let changed = changed.unwrap_or_else(|| {
        if let Some(stem) = lower.strip_suffix("ies") {
            return format!("{stem}y");
        }
        let hisses = ["sses", "shes", "ches", "xes", "zzes", "oes"].iter().any(|end| lower.ends_with(end));
        lower[..lower.len() - if hisses { 2 } else { 1 }].to_string()
    });
    format!("{before}{changed}{after}")
}

/// Nouns whose plurals the rules below get wrong. Those ending in man have a
/// rule.
const PLURALS: &[(&str, &str)] = &[
    ("person", "people"), ("woman", "women"), ("child", "children"), ("mouse", "mice"), ("louse", "lice"), ("goose", "geese"),
    ("tooth", "teeth"), ("foot", "feet"), ("ox", "oxen"), ("die", "dice"),("sheep", "sheep"), ("deer", "deer"),
    ("fish", "fish"), ("series", "series"), ("species", "species"), ("aircraft", "aircraft"), ("spacecraft", "spacecraft"),
    ("knife", "knives"), ("wife", "wives"), ("life", "lives"), ("wolf", "wolves"), ("shelf", "shelves"), ("elf", "elves"),
    ("half", "halves"), ("calf", "calves"), ("loaf", "loaves"), ("leaf", "leaves"), ("thief", "thieves"), ("scarf", "scarves"),
    ("potato", "potatoes"), ("tomato", "tomatoes"), ("hero", "heroes"), ("echo", "echoes"), ("torpedo", "torpedoes"),
    ("quiz", "quizzes"), ("cactus", "cacti"), ("staff", "staves"), ("crisis", "crises"), ("oasis", "oases"), ("axis", "axes"),
];

/// Words ending in man that aren't a kind of man.
const NOT_MEN: &[&str] = &["human", "shaman", "talisman", "german", "roman", "caiman", "ottoman"];

/// The plural of a noun, which is the last word of what it is given: door
/// key, door keys.
pub fn plural(noun: &str) -> String {
    let from = noun.rfind([' ', '-']).map_or(0, |at| at + 1);
    let (before, last) = noun.split_at(from);
    let lower = last.to_lowercase();
    if let Some((_, form)) = PLURALS.iter().find(|(one, _)| *one == lower) {
        return format!("{before}{form}");
    }
    if let Some(stem) = lower.strip_suffix("man").filter(|_| !NOT_MEN.contains(&lower.as_str())) {
        return format!("{before}{stem}men");
    }
    let vowel = |c: Option<char>| c.is_some_and(|c| "aeiou".contains(c));
    let before_end = lower.chars().rev().nth(1);
    if lower.ends_with('y') && !vowel(before_end) {
        return format!("{before}{}ies", &last[..last.len() - 1]);
    }
    let hisses = ["s", "x", "z", "ch", "sh"].iter().any(|end| lower.ends_with(end));
    format!("{noun}{}", if hisses { "es" } else { "s" })
}

/// Make the noun that some text ends with plural, and say where it begins. Any
/// that were given a plural come first, and the longest of them.
pub fn make_plural(text: &mut String, nouns: &BTreeMap<String, String>) -> usize {
    let start = |noun: &str| {
        let (from, _) = text.char_indices().rev().nth(noun.chars().count().checked_sub(1)?)?;
        let whole = !text[..from].ends_with(char::is_alphanumeric);
        (whole && text[from..].to_lowercase() == noun).then_some(from)
    };
    let given = nouns.iter().filter_map(|(noun, form)| Some((start(noun)?, form.clone()))).min();
    let (from, form) = given.unwrap_or_else(|| {
        let from = text.char_indices().rev().take_while(|(_, c)| c.is_alphanumeric() || *c == '\'').last().map_or(text.len(), |(at, _)| at);
        (from, plural(&text[from..]))
    });
    let form = if text[from..].starts_with(char::is_uppercase) { capital(&form) } else { form };
    text.truncate(from);
    text.push_str(&form);
    from
}

pub fn list(items: &[String], and: &str) -> String {
    match items {
        [] => "nothing".into(),
        [one] => one.clone(),
        [first, second] => format!("{first} {and} {second}"),
        [rest @ .., last] => format!("{}, {and} {last}", rest.join(", ")),
    }
}

pub fn capital(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::{gerund, gerunds_of_participle, plural, plural_verb, singular_verb, verb_in};

    #[test]
    fn verbs_agree() {
        for (they, she) in [
            ("take", "takes"), ("are", "is"), ("have", "has"), ("go", "goes"), ("carry", "carries"), ("play", "plays"), ("pass", "passes"),
            ("watch", "watches"), ("close", "closes"), ("fix", "fixes"), ("buzz", "buzzes"), ("lie", "lies"), ("don't", "doesn't"), ("see", "sees"),
            ("pick up", "picks up"), ("slowly turn", "slowly turns"), ("always look", "always looks"), ("fly", "flies"), ("focus", "focuses"),
            ("reply at once", "replies at once"), ("slowly multiply in size", "slowly multiplies in size"), ("only smile", "only smiles"),
            ("sometimes nod", "sometimes nods"), ("tiptoe out", "tiptoes out"), ("echo", "echoes"), ("veto", "vetoes"),
        ] {
            assert_eq!(singular_verb(they), she);
            assert_eq!(plural_verb(she), they);
            // Already as wanted
            assert_eq!(singular_verb(she), she);
            assert_eq!(plural_verb(they), they);
            assert!(verb_in(she).is_some_and(|(_, sure)| sure), "{she}");
            assert!(verb_in(they).is_some(), "{they}");
        }
        assert_eq!((singular_verb("can't"), plural_verb("must")), ("can't".into(), "must".into()));
        for (word, wanted) in [("weight", Some(false)), ("glass", Some(false)), ("take", Some(false)), ("are", Some(true)), ("don't", Some(true)), ("2s", None), ("is+a", None), ("", None)] {
            assert_eq!(verb_in(word).map(|(_, sure)| sure), wanted, "{word}");
        }
    }

    #[test]
    fn plurals() {
        for (one, many) in [
            ("card", "cards"), ("box", "boxes"), ("fairy", "fairies"), ("key", "keys"), ("bus", "buses"), ("torch", "torches"),
            ("person", "people"), ("fisherman", "fishermen"), ("man", "men"), ("human", "humans"), ("sheep", "sheep"), ("knife", "knives"),
            ("door-key", "door-keys"), ("butter knife", "butter knives"), ("gen-actor", "gen-actors"), ("piano", "pianos"), ("chief", "chiefs"),
        ] {
            assert_eq!(plural(one), many);
        }
    }

    #[test]
    fn participles() {
        for (word, form) in [("taken", "taking"), ("dropped", "dropping"), ("carried", "carrying"), ("examined", "examining"), ("opened", "opening"), ("gone", "going")] {
            assert!(gerunds_of_participle(word).contains(&form.to_string()), "{word}");
        }
    }

    #[test]
    fn gerunds() {
        for (base, form) in [
            ("prepare", "preparing"), ("take", "taking"), ("win", "winning"), ("put", "putting"), ("go", "going"),
            ("look", "looking"), ("open", "opening"), ("lie", "lying"), ("see", "seeing"), ("quit", "quitting"),
            ("wear", "wearing"), ("show", "showing"), ("dye", "dyeing"), ("wait", "waiting"), ("eat", "eating"),
            ("examine", "examining"), ("unlock", "unlocking"), ("play", "playing"), ("drop", "dropping"),
        ] {
            assert_eq!(gerund(base), form);
        }
    }
}
