use calmadventure::play::{read_world, write_world, Game};
use calmadventure::vm::Vm;
use calmadventure::world::World;
use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};

const USAGE: &str = "Usage:
  ca play <story.cas or story.cab> [--seed <number>]
  ca build <story.cas>
  ca check <story.cas>";

fn load(path: &Path) -> Result<World, String> {
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("cab")) {
        return read_world(&std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?);
    }
    let mut vm = Vm::default();
    let result = vm.compile_story(path);
    print!("{}", vm.take_output());
    result.map_err(|errors| errors.join("\n"))?;
    Ok(vm.world)
}

fn play(path: &Path, seed: u64) -> Result<(), String> {
    let (mut game, opening) = Game::start(load(path)?, seed, path.with_extension("sav"));
    print!("{opening}");
    let stdin = std::io::stdin();
    let echo = !stdin.is_terminal();
    let mut lines = stdin.lock().lines();
    while !game.over {
        print!("\n>");
        std::io::stdout().flush().ok();
        let Some(Ok(line)) = lines.next() else { break };
        if echo {
            println!("{line}");
        }
        print!("{}", game.turn(&line));
    }
    println!();
    Ok(())
}

fn run(args: Vec<String>) -> Result<(), String> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["play", story] => {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
            play(Path::new(story), now.map(|t| t.as_nanos() as u64).unwrap_or(1))
        }
        ["play", story, "--seed", seed] => play(Path::new(story), seed.parse().map_err(|_| "the seed must be a number")?),
        ["build", story] => {
            let out: PathBuf = Path::new(story).with_extension("cab");
            let bytes = write_world(&load(Path::new(story))?)?;
            std::fs::write(&out, bytes).map_err(|e| e.to_string())?;
            println!("Wrote {}.", out.display());
            Ok(())
        }
        ["check", story] => load(Path::new(story)).map(|_| println!("No problems.")),
        _ => Err(USAGE.into()),
    }
}

fn main() {
    let args = std::env::args().skip(1).collect();
    if let Err(message) = calmadventure::with_stack(move || run(args)) {
        eprintln!("{message}");
        std::process::exit(1);
    }
}
