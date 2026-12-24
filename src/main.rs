use calmadventure::file::{read_world, write_save, write_world};
use calmadventure::pack::{pack, whole};
use calmadventure::play::Game;
use calmadventure::vm::Vm;
use calmadventure::world::World;
use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};

const USAGE: &str = "Usage:
  ca play <story.cas or story.cax> [--seed <number>]
  ca build <story.cas> [<story.cax>] [--release or --debug]    --debug keeps every pattern, for debug tools to show
  ca check <story.cas>
  ca list <story.cas or story.cax> [--release or --debug]    what is in the story file, bytecode and all, as text
  ca glk <story.cas or story.cax> [--seed <number>] [--debug]    plays over RemGlk's JSON, for another program
  ca library <folder>    writes out the standard library, to read or to change
  ca image <library.cai>    lets stories that begin with `use <library.cai>` compile faster, from then on
  ca version";

/// What a story is compiled for.
#[derive(Clone, Copy, PartialEq)]
enum For {
    Play,
    Release,
    /// Finding out how it works.
    Debug,
}

/// A story, and whatever its source says while it is compiled.
fn load(path: &Path, what_for: For) -> Result<(World, String), String> {
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("cax")) {
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let world = read_world(&bytes).map_err(|why| format!("{} can't be played: {why}.", path.display()))?;
        return Ok((world, String::new()));
    }
    let mut vm = Vm::default();
    vm.compile_story(path).map_err(|errors| errors.join("\n"))?;
    let said = vm.take_output();
    Ok((if what_for == For::Debug { whole(vm.world) } else { pack(vm.world, what_for == For::Release) }, said))
}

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

fn build(story: &Path, out: &Path, what_for: For) -> Result<(), String> {
    let (world, said) = load(story, what_for)?;
    print!("{said}");
    // One to debug is big, played at once, and soon thrown away
    let bytes = if what_for == For::Debug { write_save(&world) } else { write_world(&world) };
    std::fs::write(out, bytes?).map_err(|e| format!("{}: {e}", out.display()))?;
    println!("Wrote {}.", out.display());
    Ok(())
}

fn list(story: &Path, what_for: For) -> Result<(), String> {
    let (world, _) = load(story, what_for)?;
    let text = calmadventure::list::story(&world, write_world(&world)?.len());
    // Whatever is reading it may not want it all
    std::io::stdout().write_all(text.as_bytes()).ok();
    Ok(())
}

fn run(args: Vec<String>) -> Result<(), String> {
    let mut args: Vec<&str> = args.iter().map(String::as_str).collect();
    let what_for = match (args.contains(&"--release"), args.contains(&"--debug")) {
        (true, true) => return Err("a story can be for release or to debug, but not both".into()),
        (true, false) => For::Release,
        (false, true) => For::Debug,
        (false, false) => For::Play,
    };
    args.retain(|a| !["--release", "--debug"].contains(a));
    let mut seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|t| t.as_nanos() as u64).unwrap_or(1);
    if let Some(at) = args.iter().position(|a| *a == "--seed") {
        seed = args.get(at + 1).and_then(|s| s.parse().ok()).ok_or("the seed must be a number")?;
        args.drain(at..at + 2);
    }
    match args[..] {
        ["play", story] => play(Path::new(story), seed),
        ["build", story] => build(Path::new(story), &PathBuf::from(story).with_extension("cax"), what_for),
        ["build", story, out] => build(Path::new(story), Path::new(out), what_for),
        ["check", story] => load(Path::new(story), For::Play).map(|_| println!("No problems.")),
        ["list", story] => list(Path::new(story), what_for),
        ["glk", story] => {
            let (world, _) = load(Path::new(story), what_for)?;
            calmadventure::glk::play(world, seed, std::io::stdin().lock(), std::io::stdout().lock()).map_err(|e| e.to_string())
        }
        ["library", folder] => calmadventure::source::write_library(Path::new(folder)).map_err(|e| format!("{folder}: {e}")),
        ["image", library] => calmadventure::library::write_image(Path::new(library)).map(|to| println!("Wrote {}.", to.display())),
        ["version"] => {
            println!("CalmAdventure {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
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
