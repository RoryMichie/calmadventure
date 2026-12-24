//! Whether the image of the library is ever used where a story has changed
//! what it means. Many stories are made that define things in the library's
//! own words, and each is compiled with the image and without it.
//! `cargo run --release --example collide -- 1000 [seed]`: how many stories.

#[path = "../tests/either/mod.rs"]
mod either;

use calmadventure::source::LIBRARY;
use either::{compile, difference};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::Mutex;
use std::time::Duration;

const LONGEST: Duration = Duration::from_secs(5);

/// Numbers that are the same every time.
struct Dice(u64);

impl Dice {
    fn below(&mut self, most: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % most as u64) as usize
    }

    fn of<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}

struct Library {
    /// Words that follow each other in it, a line at a time.
    lines: Vec<Vec<String>>,
    /// The heads of its definitions, `match` and `def` included.
    heads: Vec<String>,
    groups: Vec<String>,
}

fn library() -> Library {
    let mut found = Library { lines: Vec::new(), heads: Vec::new(), groups: Vec::new() };
    for (_, text) in LIBRARY {
        for line in text.lines().map(|l| l.split("//").next().unwrap().trim()) {
            let words = line.split(|c: char| !(c.is_alphanumeric() || "-_'".contains(c))).filter(|w| !w.is_empty());
            let words: Vec<String> = words.map(String::from).collect();
            if !words.is_empty() {
                found.lines.push(words);
            }
            if line.starts_with("match ") || line.starts_with("def ") {
                found.heads.push(line.split(" = ").next().unwrap().trim_end_matches('{').trim().to_string());
            }
            if let Some(rest) = line.strip_prefix("match in ") {
                found.groups.push(rest.split([':', ' ']).next().unwrap().to_string());
            }
        }
    }
    found.groups.sort();
    found.groups.dedup();
    found
}

/// One or more words from somewhere in the library.
fn some(library: &Library, dice: &mut Dice, most: usize) -> String {
    let line = dice.of(&library.lines);
    let start = dice.below(line.len());
    let count = 1 + dice.below(most);
    line[start..line.len().min(start + count)].join(" ")
}

fn addition(library: &Library, dice: &mut Dice) -> String {
    let (a, b) = (some(library, dice, 3), some(library, dice, 2));
    let word = some(library, dice, 1);
    let group = dice.of(&library.groups).clone();
    let level = *dice.of(&["", " at call", " at comparison", " at infix", " at postfix", " at primary", " at and"]);
    let head = dice.of(&library.heads).clone();
    match dice.below(26) {
        0 => format!("match{level}: {a} (x) = x"),
        1 => format!("match{level}: (x) {a} = x"),
        2 => format!("match{level}: {a} = 5"),
        3 => format!("match{level}: (x) {word} (y) = y"),
        4 => format!("match{level}: {word} (x) {b} (y) = x"),
        5 => format!("def {a} (x) = x"),
        6 => format!("def {a} = nothing"),
        7 => format!("match in {group}: {a} = 5"),
        8 => format!("match in {group}: {word} (x) = x"),
        9 => format!("match in {group}: {word}/{b} = nothing"),
        10 => format!("{a} is a number"),
        11 => format!("The {a} is a thing"),
        12 => format!("The {word} is a person\nthe {word}'s pronouns are plural"),
        13 => format!("{a} is 100"),
        14 => format!("{a} is a property"),
        15 => format!("{word} is a subclass of thing\n@declare-plural({word}, \"{b}\")"),
        16 => format!("{word} is a subclass of entity"),
        17 => format!("{a} is an action of person"),
        18 => format!("{}ing is an action of thing", word.trim_end_matches('e')),
        19 => format!("zorbing relates many people to many people\nto {word} means zorbing"),
        20 => format!("zorbing relates many people to many people, with inverse {a}"),
        21 => format!("{word} is an adjective"),
        22 => format!("def things {word} = everything visible"),
        23 => format!("replace {head} = {}", dice.of(&["nothing", "5", "\"x\"", "true"])),
        24 => format!("{head} when turns is 3 = 5"),
        // One of its own again, with a word of it changed
        _ => {
            let mut words: Vec<&str> = head.split(' ').collect();
            let at = dice.below(words.len());
            if dice.below(2) == 0 {
                words[at] = &word;
            } else {
                words.remove(at);
            }
            format!("{} = 5", words.join(" "))
        }
    }
}

fn main() {
    let mut given = std::env::args().skip(1).map(|n| n.parse().expect("a number"));
    let count: usize = given.next().unwrap_or(1000) as usize;
    let seed: u64 = given.next().unwrap_or(1);
    let library = library();
    let mut dice = Dice(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let stories: Vec<String> = (0..count)
        .map(|n| {
            let file = if n % 5 == 4 { "ministdlib.cai" } else { "stdlib.cai" };
            let more: Vec<String> = (0..1 + dice.below(3)).map(|_| addition(&library, &mut dice)).collect();
            format!("use {file}\n{}\nThe den is a room\nplay begins here\n", more.join("\n"))
        })
        .collect();

    let (next, right, changed) = (AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0));
    let wrong = Mutex::new(Vec::new());
    // Those that even the source gives no answer for, which are mistakes in
    // the compiler, but not in the image
    let stuck = Mutex::new(Vec::new());
    let half = std::thread::available_parallelism().map_or(1, |n| n.get().div_ceil(2));
    std::thread::scope(|scope| {
        for _ in 0..half {
            scope.spawn(|| loop {
                let at = next.fetch_add(1, Ordering::Relaxed);
                let Some(story) = stories.get(at) else { break };
                let source = story.clone();
                let (send, answer) = channel();
                // Nothing can stop one that never finishes, so it is left
                std::thread::Builder::new().stack_size(1 << 30).spawn(move || {
                    let from_source = compile(&source, true);
                    send.send(None).ok();
                    let from_image = compile(&source, false);
                    let alone = compile(source.lines().next().unwrap(), false);
                    let changed = alone.nodes.iter().zip(&from_source.nodes).any(|(a, b)| a.is_ok() && a != b);
                    send.send(Some((from_source.errors.is_empty(), changed, difference(&from_image, &from_source)))).ok();
                }).unwrap();
                let why = |error| if error == RecvTimeoutError::Timeout { "it never finished" } else { "it panicked" };
                if let Err(error) = answer.recv_timeout(LONGEST) {
                    stuck.lock().unwrap().push((story, why(error)));
                    continue;
                }
                let done = answer.recv_timeout(LONGEST).map(Option::unwrap);
                let (is_right, is_changed, differs) = done.unwrap_or_else(|error| (false, false, Some(format!("{}, but only with the image", why(error)))));
                right.fetch_add(is_right as usize, Ordering::Relaxed);
                changed.fetch_add(is_changed as usize, Ordering::Relaxed);
                if let Some(differs) = differs {
                    wrong.lock().unwrap().push((story, differs));
                }
            });
        }
    });
    let mut wrong = wrong.into_inner().unwrap();
    wrong.sort_by_key(|(story, _)| story.len());
    println!(
        "{count} stories, {} with no mistakes. {} changed what is in the library. {} came out differently",
        right.into_inner(),
        changed.into_inner(),
        wrong.len()
    );
    for (story, why) in stuck.into_inner().unwrap() {
        println!("\nWith the image or without it, {why}:\n{story}");
    }
    for (story, differs) in wrong.iter().take(8) {
        println!("\n{story}{}", differs.chars().take(1200).collect::<String>());
    }
    if !wrong.is_empty() {
        std::process::exit(1);
    }
}
