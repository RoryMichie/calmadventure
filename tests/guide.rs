//! The examples in docs/guide.md, which have to work and say what it says.
//! A `cas` block is a story, and a `says` or `play` block after it is what
//! compiling or playing it gives.

use calmadventure::play::Game;
use calmadventure::vm::Vm;
use calmadventure::with_stack;

const START: &str = "use stdlib.cai\nThe den is a room\nplay begins here\n";

/// Each fenced block that says what it is, with its line in the guide.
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

/// What an example gives, in the form the guide shows it.
fn run(source: &str, play: Option<&str>) -> Result<String, String> {
    let mut vm = Vm::default();
    vm.compile_text(&format!("{START}{source}"), "guide.cas").map_err(|e| e.join("\n"))?;
    let Some(play) = play else { return Ok(vm.take_output()) };
    let (mut game, _) = Game::start(vm.world, 1, "unused.sav".into());
    Ok(play.lines().filter_map(|line| line.strip_prefix('>')).map(|line| format!(">{line}\n{}", game.turn(line))).collect())
}

#[test]
fn the_guide_is_true() {
    let blocks = blocks(&include_str!("../docs/guide.md").replace("\r\n", "\n"));
    assert!(blocks.len() > 30);
    let wrong = with_stack(move || {
        let mut wrong = String::new();
        for pair in blocks.chunks(2) {
            let [(line, first, source), (_, second, wanted)] = pair else { panic!("an example has no result") };
            assert!(first == "cas" && (second == "says" || second == "play"), "line {line}: {first} then {second}");
            match run(source, (second == "play").then_some(wanted)) {
                Ok(got) if got == *wanted => {}
                Ok(got) => wrong += &format!("line {line} gave:\n{got}\n"),
                Err(error) => wrong += &format!("line {line}: {error}\n"),
            }
        }
        wrong
    });
    assert!(wrong.is_empty(), "\n{wrong}");
}
