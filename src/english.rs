//! What the VM knows of English: -ing forms, lists, and articles.

pub use crate::article::indefinite;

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
    use super::{gerund, gerunds_of_participle};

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
