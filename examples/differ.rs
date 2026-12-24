//! Whether two builds of `ca` say the same of the same stories, for changes
//! that should only make it faster. Each story is checked as it is, and then
//! with a word of it broken, many times over, as most of what can go wrong
//! unseen is in what is said of mistakes.
//! `cargo run --release --example differ -- old/ca.exe new/ca.exe games/*.cas`

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

const BROKEN: usize = 60;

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

fn broken(text: &str, dice: &mut Dice) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let can: Vec<usize> = (0..lines.len()).filter(|i| !lines[*i].trim().is_empty() && !lines[*i].starts_with("use ")).collect();
    let at = can[dice.below(can.len())];
    let mut words: Vec<String> = lines[at].split(' ').map(str::to_string).collect();
    let (one, other) = (dice.below(words.len()), dice.below(words.len()));
    match dice.below(5) {
        0 => drop(words.remove(one)),
        1 => words[one].push_str("zq"),
        2 => words.insert(one, words[one].clone()),
        3 => words.swap(one, other),
        _ => words[one].insert(0, '#'),
    }
    lines[at] = words.join(" ");
    lines.join("\n")
}

/// What a build says of a story, and how many milliseconds it took.
fn check(build: &Path, story: &Path) -> ((Option<i32>, String, String), f64) {
    let began = Instant::now();
    let done = Command::new(build).arg("check").arg(story).output().expect("ca runs");
    let time = began.elapsed().as_secs_f64() * 1000.0;
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).to_string();
    ((done.status.code(), text(&done.stdout), text(&done.stderr)), time)
}

fn main() {
    let paths: Vec<PathBuf> = std::env::args().skip(1).map(PathBuf::from).collect();
    let [old, new, games @ ..] = &paths[..] else { panic!("give two builds of ca, and some stories") };
    let [old, new] = [old, new].map(|p| p.canonicalize().expect("a build of ca"));
    let folder = std::env::temp_dir().join(format!("ca-differ-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();

    let mut dice = Dice(7);
    let mut stories = Vec::new();
    for game in games {
        let text = std::fs::read_to_string(game).unwrap();
        let name = game.file_stem().unwrap().to_string_lossy();
        let best = |build| (0..3).map(|_| check(build, game).1).fold(f64::MAX, f64::min);
        println!("{name}: {:.0} ms, and then {:.0} ms", best(&old), best(&new));
        for n in 0..=BROKEN {
            let path = folder.join(format!("{name}{n}.cas"));
            std::fs::write(&path, if n == 0 { text.clone() } else { broken(&text, &mut dice) }).unwrap();
            stories.push(path);
        }
    }

    let next = AtomicUsize::new(0);
    let differ = Mutex::new(Vec::new());
    let mistakes = AtomicUsize::new(0);
    let half = std::thread::available_parallelism().map_or(1, |n| n.get().div_ceil(2));
    std::thread::scope(|scope| {
        for _ in 0..half {
            scope.spawn(|| {
                while let Some(story) = stories.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let (before, after) = (check(&old, story).0, check(&new, story).0);
                    if before.0 != Some(0) {
                        mistakes.fetch_add(1, Ordering::Relaxed);
                    }
                    if before != after {
                        differ.lock().unwrap().push((story, before, after));
                    }
                }
            });
        }
    });
    let differ = differ.into_inner().unwrap();
    println!("{} stories, {} with mistakes, {} said differently", stories.len(), mistakes.into_inner(), differ.len());
    for (story, before, after) in differ.iter().take(4) {
        println!("\n{}\nbefore: {}{}\nafter: {}{}", story.display(), before.1, before.2, after.1, after.2);
    }
    if differ.is_empty() {
        // Only what was made above is in it
        std::fs::remove_dir_all(&folder).unwrap();
    } else {
        std::process::exit(1);
    }
}
