//! The examples in docs/start.md, guide.md, cavm.md and book, which have
//! to work and say what those say. A `cas` block is a story, and `cas more`
//! adds to the one before. The block after it is what comes of it:
//!
//!   says   what compiling it prints
//!   fails  why it doesn't compile, or why running it does not work
//!   play   what is typed and said when it is played
//!   code   the bytecode of what it defines, once packed, as `ca list` has it
//!   bytes  the same as numbers: a place, some hex, and what it is
//!
//! `cas games/house.cas` is the story in that file, and a `from` block with a
//! file's name is some of what is in it. `play 3` is played with that seed.

use calmadventure::list;
use calmadventure::pack::pack;
use calmadventure::play::Game;
use calmadventure::vm::Vm;
use calmadventure::with_stack;
use std::cell::RefCell;
use std::rc::Rc;

/// What a story begins with, if it doesn't say what it uses.
const GUIDE: &str = "use stdlib.cai\nThe den is a room\nplay begins here\n";
const SPEC: &str = "use kernel.cai\nuse objects.cai\nitem is a class\n";
const FILE: &str = "example.cas";

/// Each fenced block that says what it is, with its line in the file.
fn blocks(text: &str) -> Vec<(usize, String, String)> {
    let mut blocks = Vec::new();
    let mut open: Option<(usize, String, String)> = None;
    for (index, line) in text.lines().enumerate() {
        match (line.strip_prefix("```"), &mut open) {
            (Some(_), Some(_)) => blocks.extend(open.take()),
            (Some(kind), None) => open = Some((index + 1, kind.into(), String::new())),
            (None, Some((_, _, body))) => *body += &format!("{line}\n"),
            (None, None) => {}
        }
    }
    blocks.retain(|(_, kind, _)| !kind.is_empty());
    blocks
}

/// A file of this repository, by its name from the top.
fn file(name: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(name);
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{name}: {e}")).replace("\r\n", "\n")
}

fn play(vm: Vm, seed: u64, wanted: &str) -> String {
    // A line can be a command, or wanted by `@input` in the middle of one
    let lines: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(wanted.lines().rev().filter_map(|line| line.strip_prefix('>')).map(String::from).collect()));
    let shown = Rc::new(RefCell::new(String::new()));
    let next = {
        let (lines, shown) = (lines.clone(), shown.clone());
        move |said: &str| {
            let line = lines.borrow_mut().pop()?;
            *shown.borrow_mut() += &format!("{said}>{line}\n");
            Some(line)
        }
    };
    let (mut game, _) = Game::start_reading(vm.world, seed,"unused.sav".into(), Some(Box::new(next.clone())));
    let mut said = String::new();
    while let Some(line) = next(&said) {
        said = game.turn(&line);
    }
    shown.take() + &said
}

/// The bytecode of what the example defines. How the library's definitions
/// are numbered is left out, since adding to it changes that.
fn code(vm: Vm) -> String {
    let all = list::story(&pack(vm.world, false), 0);
    let defs = all.split("\nDefinitions\n").nth(1).unwrap().split("\nClosures\n").next().unwrap();
    let mut out = String::new();
    let mut ours = false;
    for line in defs.lines() {
        if !line.starts_with(' ') {
            let head = line.split_once(": ").and_then(|(_, rest)| rest.split_once(&format!(" ({FILE}:")));
            ours = head.is_some();
            if let Some((head, _)) = head {
                out += &format!("{head}\n");
            }
        } else if ours {
            match line.split_once("call ") {
                Some((before, call)) => out += &format!("{before}call {}\n", call.trim_start_matches(|c: char| c.is_ascii_digit()).trim_start_matches(": ")),
                None => out += &format!("{line}\n"),
            }
        }
    }
    out
}

/// The bytes there really are, if those shown aren't them.
fn bytes(vm: Vm, wanted: &str) -> String {
    let shown: Vec<u8> = wanted
        .lines()
        .filter_map(|line| line.trim_start().split_once("  "))
        .flat_map(|(_, rest)| rest.split("  ").next().unwrap().split(' '))
        .map(|byte| u8::from_str_radix(byte, 16).unwrap())
        .collect();
    let world = pack(vm.world, false);
    let def = world.defs.iter().find(|d| &*d.file == FILE && d.head.contains("#play-start")).unwrap();
    let code = def.code.borrow();
    let real = &code.as_ref().unwrap().bytes;
    if real[..] == shown[..] { wanted.into() } else { format!("{real:02x?}\n") }
}

/// What an example gives, in the form the file shows it.
fn run(start: &str, source: &str, kind: &str, wanted: &str) -> Result<String, String> {
    let mut vm = Vm::default();
    let start = if source.starts_with("use ") { "" } else { start };
    let (kind, seed) = kind.split_once(' ').map_or((kind, 1), |(kind, seed)| (kind, seed.parse().unwrap()));
    let result = vm.compile_text(&format!("{start}{source}"), FILE).map_err(|e| e.join("\n"));
    if let ("fails", Err(error)) = (kind, &result) {
        // Without where that was
        let why = error.lines().next().unwrap();
        return Ok(why.strip_prefix(&format!("{FILE}:")).and_then(|w| w.split_once(": ")).map_or(why, |(_, why)| why).to_string() + "\n");
    }
    result?;
    Ok(match kind {
        "play" => play(vm, seed, wanted),
        "code" => code(vm),
        "bytes" => bytes(vm, wanted),
        "says" => vm.take_output(),
        "fails" => return Err("nothing went wrong".into()),
        _ => return Err(format!("there is no kind of result called {kind}")),
    })
}

fn check(text: &str, start: &'static str, least: usize) {
    let mut blocks = blocks(&text.replace("\r\n", "\n"));
    blocks.retain(|(line, kind, body)| {
        let Some(name) = kind.strip_prefix("from ") else { return true };
        assert!(file(name).contains(body), "line {line}: this isn't in {name}");
        false
    });
    for (_, kind, body) in &mut blocks {
        if let Some(name) = kind.strip_prefix("cas ").filter(|name| name.contains('.')) {
            *body = file(name);
            *kind = "cas".into();
        }
    }
    let mut story = String::new();
    let mut examples = Vec::new();
    let mut blocks = blocks.into_iter().peekable();
    while let Some((line, first, source)) = blocks.next() {
        assert!(first.starts_with("cas"), "line {line}: {first} without a story");
        if first == "cas" {
            story.clear();
        }
        story += &source;
        assert!(blocks.peek().is_some_and(|(_, kind, _)| !kind.starts_with("cas")), "line {line}: an example has no result");
        while let Some((line, kind, wanted)) = blocks.next_if(|(_, kind, _)| !kind.starts_with("cas")) {
            examples.push((line, story.clone(), kind, wanted));
        }
    }
    assert!(examples.len() >= least, "only {} examples", examples.len());
    // They don't depend on each other, so several can be done at once
    let share = examples.len().div_ceil(4);
    let parts: Vec<_> = examples.chunks(share).map(|part| part.to_vec()).collect();
    let work = |part: Vec<(usize, String, String, String)>| {
        std::thread::spawn(move || {
            with_stack(move || {
                let mut wrong = String::new();
                for (line, story, kind, wanted) in part {
                    match run(start, &story, &kind, &wanted) {
                        Ok(got) if got == wanted => {}
                        Ok(got) => wrong += &format!("line {line} gave:\n{got}\n"),
                        Err(error) => wrong += &format!("line {line}: {error}\n"),
                    }
                }
                wrong
            })
        })
    };
    let running: Vec<_> = parts.into_iter().map(work).collect();
    let wrong: String = running.into_iter().map(|part| part.join().unwrap()).collect();
    assert!(wrong.is_empty(), "\n{wrong}");
}

#[test]
fn the_first_game_is_true() {
    check(include_str!("../docs/start.md"), GUIDE, 5);
}

#[test]
fn the_guide_is_true() {
    check(include_str!("../docs/guide.md"), GUIDE, 20);
}

/// Its examples are whole stories, with every `use` they need.
#[test]
fn the_book_is_true() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/book");
    let read = |name: &str| std::fs::read_to_string(folder.join(name)).unwrap();
    for name in read("contents.txt").lines() {
        let text = read(name);
        println!("{name}");
        if text.contains("```cas") {
            check(&text, "", 1);
        }
    }
}

#[test]
fn the_spec_is_true() {
    check(include_str!("../docs/cavm.md"), SPEC, 90);
}
