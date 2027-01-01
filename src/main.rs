use calmadventure::command::{self, load, what_for, For};
use calmadventure::play::Game;
use std::io::{BufRead, IsTerminal, Write};
use std::path::Path;

const USAGE: &str = "Usage:
  ca play <story.cas or story.cax> [--seed <number>]
  ca build <story.cas> [<story.cax>] [--release or --debug]    --debug keeps every pattern, for debug tools to show
  ca check <story.cas>
  ca list <story.cas or story.cax> [--release or --debug]    what is in the story file, bytecode and all, as text
  ca glk <story.cas or story.cax> [--seed <number>] [--debug]    plays over RemGlk's JSON, for another program
  ca library <folder>    writes out the standard library, to read or to change
  ca image <library.cai>    lets stories that begin with `use <library.cai>` compile faster, from then on
  ca version";

fn play(path: &Path, seed: u64) -> Result<(), String> {
    let (world, said) = load(path, For::Play)?;
    print!("{said}");
    let reader = Box::new(|said: &str| {
        // A question can be its own prompt: "Name: " without a new line
        let prompt = if said.is_empty() || said.ends_with('\n') { ">" } else { "" };
        read_line(&format!("{said}{prompt}"))
    });
    let (mut game, opening) = Game::start_reading(world, seed, path.with_extension("sav"), Some(reader));
    print!("{opening}");
    while !game.over {
        let Some(line) = read_line("\n>") else { break };
        print!("{}", game.turn(&line));
    }
    println!();
    Ok(())
}

/// A line that is typed, or piped in, in which case it is shown too.
fn read_line(prompt: &str) -> Option<String> {
    print!("{prompt}");
    std::io::stdout().flush().ok();
    let stdin = std::io::stdin();
    let line = stdin.lock().lines().next()?.ok()?;
    if !stdin.is_terminal() {
        println!("{line}");
    }
    Some(line)
}

fn run(args: Vec<String>) -> Result<(), String> {
    let mut args: Vec<&str> = args.iter().map(String::as_str).collect();
    let what_for = what_for(&mut args)?;
    let mut seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|t| t.as_nanos() as u64).unwrap_or(1);
    if let Some(at) = args.iter().position(|a| *a == "--seed") {
        seed = args.get(at + 1).and_then(|s| s.parse().ok()).ok_or("the seed must be a number")?;
        args.drain(at..at + 2);
    }
    match args[..] {
        ["play", story] => play(Path::new(story), seed),
        ["glk", story] => {
            let (world, _) = load(Path::new(story), what_for)?;
            calmadventure::glk::play(world, seed, std::io::stdin().lock(), std::io::stdout().lock()).map_err(|e| e.to_string())
        }
        _ => command::run(&args, what_for, &mut std::io::stdout()).unwrap_or_else(|| Err(USAGE.into())),
    }
}

fn main() {
    let args = std::env::args().skip(1).collect();
    if let Err(message) = calmadventure::with_stack(move || run(args)) {
        eprintln!("{message}");
        std::process::exit(1);
    }
}
