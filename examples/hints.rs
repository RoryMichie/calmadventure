//! How good what is said of mistakes is. Lines of stories have a word left
//! out or misspelt, and this counts how often each build of `ca` says the
//! word that it was, and how often it says that first.
//! `cargo run --release --example hints -- old/ca.exe new/ca.exe games/*.cas`

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

const BROKEN: usize = 150;

/// Numbers that are the same every time.
struct Dice(u64);

impl Dice {
    fn below(&mut self, most: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % most as u64) as usize
    }
}

struct Broken {
    path: PathBuf,
    line: String,
    word: String,
    left_out: bool,
}

/// A story with one word wrong, and which it was.
fn broken(text: &str, dice: &mut Dice) -> (String, String, String, bool) {
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    loop {
        let at = dice.below(lines.len());
        let line = lines[at].clone();
        if line.starts_with("use ") || line.trim_start().starts_with("//") {
            continue;
        }
        let mut words: Vec<String> = line.split(' ').map(str::to_string).collect();
        let one = dice.below(words.len());
        let word = words[one].clone();
        // Anything goes in a quote
        let is_quoted = words[..one].iter().map(|w| w.matches('"').count()).sum::<usize>() % 2 == 1;
        if is_quoted || word.is_empty() || !word.chars().all(char::is_alphabetic) {
            continue;
        }
        let left_out = word.len() < 3 || dice.below(2) == 0;
        if left_out {
            words.remove(one);
        } else {
            let mut letters: Vec<char> = word.chars().collect();
            let place = dice.below(letters.len() - 1);
            match dice.below(3) {
                0 => drop(letters.remove(place)),
                1 => letters.swap(place, place + 1),
                _ => letters[place] = 'x',
            }
            words[one] = letters.into_iter().collect();
            if words[one] == word {
                continue;
            }
        }
        lines[at] = words.join(" ");
        return (lines.join("\n"), lines[at].trim().to_string(), word.to_lowercase(), left_out);
    }
}

/// The first thing a build says, if it can't read a line.
fn said(build: &Path, story: &Path) -> Option<String> {
    let done = Command::new(build).arg("check").arg(story).output().expect("ca runs");
    let text = [done.stdout, done.stderr].concat();
    String::from_utf8_lossy(&text).lines().find(|line| line.contains("I can't read this")).map(String::from)
}

/// Where the word is in what was said, from 0.
fn place(said: &str, word: &str) -> Option<usize> {
    let (_, hints) = said.rsplit_once(" Expected ").or_else(|| said.rsplit_once(" Did you mean "))?;
    hints.trim_end_matches(['.', '?']).split(", or ").position(|hint| hint.trim_matches('"') == word)
}

fn main() {
    let paths: Vec<PathBuf> = std::env::args().skip(1).map(PathBuf::from).collect();
    let [old, new, games @ ..] = &paths[..] else { panic!("give two builds of ca, and some stories") };
    let builds = [old, new].map(|p| p.canonicalize().expect("a build of ca"));
    let folder = std::env::temp_dir().join(format!("ca-hints-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();

    let mut dice = Dice(7);
    let mut stories = Vec::new();
    for game in games {
        let text = std::fs::read_to_string(game).unwrap().replace("\r\n", "\n");
        let name = game.file_stem().unwrap().to_string_lossy();
        for n in 0..BROKEN {
            let path = folder.join(format!("{name}{n}.cas"));
            let (text, line, word, left_out) = broken(&text, &mut dice);
            std::fs::write(&path, text).unwrap();
            stories.push(Broken { path, line, word, left_out });
        }
    }

    let half = std::thread::available_parallelism().map_or(1, |n| n.get().div_ceil(2));
    let mut all: Vec<Vec<Option<String>>> = Vec::new();
    for build in &builds {
        let began = Instant::now();
        let next = AtomicUsize::new(0);
        let found = Mutex::new(vec![None; stories.len()]);
        std::thread::scope(|scope| {
            for _ in 0..half {
                scope.spawn(|| loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(story) = stories.get(index) else { break };
                    let what = said(build, &story.path);
                    found.lock().unwrap()[index] = what;
                });
            }
        });
        println!("{}: {} ms", build.display(), began.elapsed().as_millis());
        all.push(found.into_inner().unwrap());
    }
    for left_out in [true, false] {
        println!("{}", if left_out { "left out" } else { "misspelt" });
        for (which, found) in ["before", "after"].iter().zip(&all) {
            let places: Vec<Option<usize>> = stories.iter().zip(found).filter(|(s, _)| s.left_out == left_out).filter_map(|(s, said)| said.as_ref().map(|said| place(said, &s.word))).collect();
            let has = |most: usize| places.iter().filter(|p| p.is_some_and(|p| p < most)).count();
            println!("  {which}: {} can't be read, {} say the word, {} say it first", places.len(), has(usize::MAX), has(1));
        }
    }
    // What is still said without the word, for the next idea
    let missed = stories.iter().zip(&all[1]).filter_map(|(s, said)| said.as_ref().filter(|said| place(said, &s.word).is_none()).map(|said| (s, said)));
    for (story, said) in missed.take(25) {
        println!("\n{} ({})\n{}", story.line, story.word, said.split_once(": ").map_or(&**said, |(_, said)| said));
    }
    // Only what was made above is in it
    std::fs::remove_dir_all(&folder).unwrap();
}
