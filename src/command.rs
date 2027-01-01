//! What `ca` can be asked to do other than play, whether by a command line
//! or by a program that has it as a library.

use crate::file::{read_world, write_save, write_world};
use crate::library::Made;
use crate::pack::{pack, whole};
use crate::vm::Vm;
use crate::world::World;
use std::io::Write;
use std::path::{Path, PathBuf};

/// What a story is compiled for.
#[derive(Clone, Copy, PartialEq)]
pub enum For {
    Play,
    Release,
    /// Finding out how it works.
    Debug,
}

/// Take what the story is for out of some arguments.
pub fn what_for(args: &mut Vec<&str>) -> Result<For, String> {
    let what_for = match (args.contains(&"--release"), args.contains(&"--debug")) {
        (true, true) => return Err("a story can be for release or to debug, but not both".into()),
        (true, false) => For::Release,
        (false, true) => For::Debug,
        (false, false) => For::Play,
    };
    args.retain(|a| !["--release", "--debug"].contains(a));
    Ok(what_for)
}

/// A story, and whatever its source says while it is compiled.
pub fn load(path: &Path, what_for: For) -> Result<(World, String), String> {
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

fn build(story: &Path, out: &Path, what_for: For, say: &mut dyn Write) -> Result<(), String> {
    let (world, said) = load(story, what_for)?;
    write!(say, "{said}").ok();
    // Making it as small as it can be takes longer than compiling it, so
    // that is only for one to give to others
    let bytes = if what_for == For::Release { write_world(&world) } else { write_save(&world) };
    std::fs::write(out, bytes?).map_err(|e| format!("{}: {e}", out.display()))?;
    writeln!(say, "Wrote {}.", out.display()).ok();
    Ok(())
}

fn list(story: &Path, what_for: For, say: &mut dyn Write) -> Result<(), String> {
    let (world, _) = load(story, what_for)?;
    let text = crate::list::story(&world, write_world(&world)?.len());
    // Whatever is reading it may not want it all
    say.write_all(text.as_bytes()).ok();
    Ok(())
}

/// Do what some arguments ask, or nothing if they aren't any of these.
pub fn run(args: &[&str], what_for: For, say: &mut dyn Write) -> Option<Result<(), String>> {
    Some(match args {
        ["build", story] => build(Path::new(story), &PathBuf::from(story).with_extension("cax"), what_for, say),
        ["build", story, out] => build(Path::new(story), Path::new(out), what_for, say),
        ["check", story] => load(Path::new(story), For::Play).map(|_| {
            writeln!(say, "No problems.").ok();
        }),
        ["list", story] => list(Path::new(story), what_for, say),
        ["library", folder] => crate::source::write_library(Path::new(folder)).map_err(|e| format!("{folder}: {e}")),
        ["image", library] => crate::library::write_image(Path::new(library)).map(|made| {
            match made {
                Made::Written(to) => writeln!(say, "Wrote {}.", to.display()),
                Made::Current(to) => writeln!(say, "{} is already up to date.", to.display()),
                Made::Included => writeln!(say, "{library} is the same as the one CalmAdventure comes with, which needs no image."),
            }
            .ok();
        }),
        ["version"] => {
            writeln!(say, "CalmAdventure {}", env!("CARGO_PKG_VERSION")).ok();
            Ok(())
        }
        _ => return None,
    })
}
