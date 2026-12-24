//! The examples in docs/start.md and docs/guide.md, which have to work and
//! say what those say. A `cas` block is a story, and `cas more` adds to the
//! one before. A `says` or `play` block after it is what compiling or
//! playing it gives.

use calmadventure::play::Game;
use calmadventure::vm::Vm;
use calmadventure::with_stack;
use std::cell::RefCell;
use std::rc::Rc;

const START: &str = "use stdlib.cai\nThe den is a room\nplay begins here\n";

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

/// What an example gives, in the form the file shows it.
fn run(source: &str, play: Option<&str>) -> Result<String, String> {
    let mut vm = Vm::default();
    let start = if source.starts_with("use ") { "" } else { START };
    vm.compile_text(&format!("{start}{source}"), "guide.cas").map_err(|e| e.join("\n"))?;
    let Some(play) = play else { return Ok(vm.take_output()) };
    // A line can be a command, or wanted by `@input` in the middle of one
    let lines: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(play.lines().rev().filter_map(|line| line.strip_prefix('>')).map(String::from).collect()));
    let shown = Rc::new(RefCell::new(String::new()));
    let next = {
        let (lines, shown) = (lines.clone(), shown.clone());
        move |said: &str| {
            let line = lines.borrow_mut().pop()?;
            *shown.borrow_mut() += &format!("{said}>{line}\n");
            Some(line)
        }
    };
    let (mut game, _) = Game::start_reading(vm.world, 1, "unused.sav".into(), Some(Box::new(next.clone())));
    let mut said = String::new();
    while let Some(line) = next(&said) {
        said = game.turn(&line);
    }
    Ok(shown.take() + &said)
}

fn check(text: &str, least: usize) {
    let blocks = blocks(&text.replace("\r\n", "\n"));
    assert!(blocks.len() >= least);
    let wrong = with_stack(move || {
        let mut wrong = String::new();
        let mut story = String::new();
        for pair in blocks.chunks(2) {
            let [(line, first, source), (_, second, wanted)] = pair else { panic!("an example has no result") };
            assert!(first.starts_with("cas") && (second == "says" || second == "play"), "line {line}: {first} then {second}");
            if first == "cas" {
                story.clear();
            }
            story += source;
            match run(&story, (second == "play").then_some(wanted)) {
                Ok(got) if got == *wanted => {}
                Ok(got) => wrong += &format!("line {line} gave:\n{got}\n"),
                Err(error) => wrong += &format!("line {line}: {error}\n"),
            }
        }
        wrong
    });
    assert!(wrong.is_empty(), "\n{wrong}");
}

#[test]
fn the_first_game_is_true() {
    check(include_str!("../docs/start.md"), 10);
}

#[test]
fn the_guide_is_true() {
    check(include_str!("../docs/guide.md"), 40);
}
