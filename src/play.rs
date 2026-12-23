//! A game in progress, for whatever is showing it: a console, a test, or
//! Intfic by way of `glk`. Undo, restart, save and restore are the host's, and all are
//! a matter of which `World` is current.

use crate::vm::{Outcome, Request, Signal, Vm};
use crate::world::World;
use std::path::{Path, PathBuf};

const NAME: &[u8] = b"CalmAdventure ";
const MAGIC: &[u8] = b"CalmAdventure 9\n";
const MAX_UNDO: usize = 200;

pub struct Game {
    story: World,
    vm: Vm,
    /// The world as it was before each turn.
    past: Vec<World>,
    seed: u64,
    save_path: PathBuf,
    pub over: bool,
    /// Whether what shows the game will be asked which file to use. If not,
    /// saves all go to one.
    pub asks: bool,
    /// What a file is wanted for, until `answer` gives one.
    pub asking: Option<Ask>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Ask {
    Save,
    Restore,
}

pub fn write_world(world: &World) -> Result<Vec<u8>, String> {
    let mut bytes = MAGIC.to_vec();
    bytes.extend(postcard::to_stdvec(world).map_err(|e| e.to_string())?);
    Ok(bytes)
}

pub fn read_world(bytes: &[u8]) -> Result<World, String> {
    let body = bytes.strip_prefix(MAGIC).ok_or(if bytes.starts_with(NAME) {
        "it was made by another version of CalmAdventure"
    } else {
        "it isn't a CalmAdventure file"
    })?;
    postcard::from_bytes(body).map_err(|e| e.to_string())
}

impl Game {
    /// Begin a compiled story. Gives the game and its opening text.
    pub fn start(story: World, seed: u64, save_path: PathBuf) -> (Game, String) {
        let vm = Vm::new(story.clone());
        let seed = if story.fixed_dice { 1 } else { seed };
        let mut game = Game { story, vm, past: Vec::new(), seed, save_path, over: false, asks: false, asking: None };
        let result = game.vm.start(seed);
        let text = game.finish(result);
        (game, text)
    }

    pub fn turn(&mut self, line: &str) -> String {
        let before = self.vm.world.clone();
        self.vm.turned = false;
        let result = self.vm.turn(line);
        if self.vm.turned && !matches!(result, Err(Signal::Host(_))) {
            self.past.push(before);
            if self.past.len() > MAX_UNDO {
                self.past.remove(0);
            }
        }
        self.finish(result)
    }

    fn finish(&mut self, result: Outcome) -> String {
        match result {
            Ok(_) | Err(Signal::Stop) => {}
            Err(Signal::Fault(message)) => self.vm.out.push_str(&format!("[Something is wrong with this story: {message}]\n")),
            Err(Signal::Host(request)) => {
                let answer = self.request(request);
                self.vm.out.push_str(&answer);
            }
        }
        self.vm.take_output()
    }

    fn request(&mut self, request: Request) -> String {
        match request {
            Request::Quit => {
                self.over = true;
                String::new()
            }
            Request::Undo => match self.past.pop() {
                Some(world) => {
                    self.vm.replace_world(world);
                    "Undone.\n".into()
                }
                None => "There is nothing to undo.\n".into(),
            },
            Request::Restart => {
                // A new game, so a new seed, but one that follows from the
                // old so a transcript replays
                self.seed = self.seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                self.vm = Vm::new(self.story.clone());
                self.past.clear();
                let result = self.vm.start(self.seed);
                self.finish(result)
            }
            Request::Save => self.with_file(Ask::Save),
            Request::Restore => self.with_file(Ask::Restore),
        }
    }

    fn with_file(&mut self, ask: Ask) -> String {
        self.asking = Some(ask);
        if self.asks {
            return String::new();
        }
        let path = self.save_path.clone();
        self.answer(Some(&path))
    }

    /// Go on with what a file was wanted for, or not, if none was chosen.
    pub fn answer(&mut self, path: Option<&Path>) -> String {
        let Some(ask) = self.asking.take() else { return String::new() };
        let done = match (ask, path) {
            (_, None) => return "Never mind.\n".into(),
            (Ask::Save, Some(path)) => write_world(&self.vm.world).and_then(|bytes| std::fs::write(path, bytes).map_err(|e| e.to_string())),
            (Ask::Restore, Some(path)) => std::fs::read(path).map_err(|e| e.to_string()).and_then(|bytes| read_world(&bytes)).and_then(|world| {
                if world.story != self.story.story {
                    return Err("it was saved in another story, or before this one was changed".into());
                }
                let before = self.vm.replace_world(world);
                self.past.push(before);
                Ok(())
            }),
        };
        match (ask, done) {
            (Ask::Save, Ok(())) => "Saved.\n".into(),
            (Ask::Restore, Ok(())) => "Restored.\n".into(),
            (Ask::Save, Err(why)) => format!("The game could not be saved: {why}.\n"),
            (Ask::Restore, Err(why)) => format!("The game could not be restored: {why}.\n"),
        }
    }

    /// The status line as it is now.
    pub fn status(&mut self) -> String {
        self.vm.status()
    }
}
