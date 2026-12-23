//! Choosing "a" or "an" from a word's spelling. A port of the rules of the
//! `indefinite` npm package, which the original used: numbers by how they
//! are read aloud, acronyms by their first letter's name, and everything
//! else by first letter with a list of words that sound unlike they look.

/// Words whose first letter is a consonant pronounced like a vowel (hour)
/// or a vowel pronounced like a consonant (unicorn).
const IRREGULAR: &[&str] = &[
    // eu like y
    "eunuch", "eucalyptus", "eugenics", "eulogy", "euphemism", "euphony", "euphoria", "eureka",
    "euro", "european", "euphemistic", "euphonic", "euphoric",
    "euphemistically", "euphonically", "euphorically",
    // silent h
    "heir", "heiress", "herb", "homage", "honesty", "honor", "honour", "honoree", "hour",
    "honest", "honorous", "honorific", "honorable", "honourable",
    "honestly", "hourly",
    // o like w
    "one", "ouija", "once",
    // u like y
    "ubiquity", "udometer", "ufo", "uke", "ukelele", "ululate", "unicorn", "unicycle", "uniform",
    "unify", "union", "unison", "unit", "unity", "universe", "university", "upas", "ural", "uranium",
    "urea", "ureter", "urethra", "urine", "urologist", "urology", "urus", "usage", "use", "user", "usual", "usurp",
    "usurper", "usury", "utensil", "uterus", "utility", "utopia", "utricle", "uvarovite", "uvea", "uvula", "utah",
    "utahn",
    "ubiquitous", "ugandan", "ukrainian", "unanimous", "unicameral", "unified", "unique", "unisex",
    "universal", "urinal", "urological", "useful", "useless", "usurious", "utilitarian",
    "utopic",
    "ubiquitously", "unanimously", "unicamerally", "uniquely", "universally", "urologically", "usefully",
    "uselessly", "usuriously",
    // y like i
    "yttria", "yggdrasil", "ylem", "yperite", "ytterbia", "ytterbium", "yttrium",
    "ytterbous", "ytterbic", "yttric",
    // single letters
    "f", "h", "l", "m", "n", "r", "s", "u", "x",
];

fn starts_with_vowel(word: &str) -> bool {
    matches!(word.chars().next(), Some('a' | 'e' | 'i' | 'o' | 'u' | 'A' | 'E' | 'I' | 'O' | 'U'))
}

/// Whether `part`, or `part` without `ending`, is in the irregular list.
/// With an ending, a remainder of one letter or fewer does not count.
fn is_irregular(part: &str, ending: Option<&str>) -> bool {
    let word = match ending {
        Some(ending) => {
            let word = part.strip_suffix(ending).unwrap_or(part);
            if word.chars().count() <= 1 {
                return false;
            }
            word
        }
        None => part,
    };
    IRREGULAR.contains(&word)
}

fn number_article(word: &str) -> &'static str {
    let number: String = word
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == ',')
        .filter(|c| *c != ',')
        .collect();
    let eleven_or_eighteen = number.starts_with("11") || number.starts_with("18");
    if !(eleven_or_eighteen || number.starts_with('8')) {
        return "a";
    }
    // Four digits starting 11 or 18 could be read either way ("eleven
    // hundred", "one thousand one hundred"); the formal reading wins
    if eleven_or_eighteen && number.len() == 4 {
        "a"
    } else if eleven_or_eighteen && (number.len() - 2) % 3 == 0 {
        "an"
    } else if number.starts_with('8') {
        "an"
    } else {
        "a"
    }
}

fn acronym_article(word: &str) -> &'static str {
    let irregular = matches!(word.chars().next(), Some('U' | 'F' | 'H' | 'L' | 'M' | 'N' | 'R' | 'S' | 'X'));
    if starts_with_vowel(word) == irregular { "a" } else { "an" }
}

fn other_article(word: &str) -> &'static str {
    // Only the first word, and of that only what precedes a hyphen or a
    // possessive
    let first = word
        .split(|c: char| c.is_whitespace() || c == '\'' || c == '-')
        .next()
        .unwrap_or("")
        .to_lowercase();
    let irregular = [None, Some("s"), Some("es"), Some("ed")].iter().any(|ending| is_irregular(&first, *ending));
    if starts_with_vowel(word) != irregular { "an" } else { "a" }
}

/// The word with its indefinite article: "a rusty sword", "an hour".
pub fn indefinite(word: &str) -> String {
    let starts_with_number = matches!(word.chars().next(), Some(c) if c.is_ascii_digit() || c == ',');
    let first_word = word.split(' ').next().unwrap_or("");
    let acronym = !first_word.is_empty() && first_word.chars().all(|c| c.is_ascii_uppercase());
    let article = if starts_with_number {
        number_article(word)
    } else if acronym {
        acronym_article(word)
    } else {
        other_article(word)
    };
    format!("{} {}", article, word)
}

#[cfg(test)]
mod tests {
    use super::indefinite;

    #[test]
    fn numbers_follow_how_they_are_read() {
        assert_eq!(indefinite("8 ball"), "an 8 ball");
        assert_eq!(indefinite("11 men"), "an 11 men");
        assert_eq!(indefinite("18,000 men"), "an 18,000 men");
        assert_eq!(indefinite("1100 men"), "a 1100 men");
        assert_eq!(indefinite("7 men"), "a 7 men");
        assert_eq!(indefinite("180 men"), "a 180 men");
    }

    #[test]
    fn acronyms_follow_the_first_letter_name() {
        assert_eq!(indefinite("FBI agent"), "an FBI agent");
        assert_eq!(indefinite("UFO"), "a UFO");
        assert_eq!(indefinite("NASA probe"), "an NASA probe");
        assert_eq!(indefinite("CIA agent"), "a CIA agent");
        assert_eq!(indefinite("EU law"), "an EU law");
    }

    #[test]
    fn plurals_and_past_forms_of_irregular_words() {
        assert_eq!(indefinite("hours-long wait"), "an hours-long wait");
        // "used" is not caught: taking "ed" off leaves "us", and "use" is
        // the listed word. The original has the same gap.
        assert_eq!(indefinite("used car"), "an used car");
        assert_eq!(indefinite("uses"), "a uses");
        assert_eq!(indefinite("user's guide"), "a user's guide");
        assert_eq!(indefinite("x"), "an x");
        assert_eq!(indefinite("us"), "an us");
    }
}
