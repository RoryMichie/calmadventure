//! A game in progress, for whatever is showing it: a console, a test, one
//! day Intfic. Undo, restart, save and restore are the host's, and all are
//! a matter of which `World` is current.

use crate::vm::{Outcome, Request, Signal, Vm};
use crate::world::World;
use std::path::PathBuf;

const MAGIC: &[u8] = b"CalmAdventure 5\n";
const MAX_UNDO: usize = 200;

pub struct Game {
    story: World,
    vm: Vm,
    /// The world as it was before each turn.
    past: Vec<World>,
    seed: u64,
    save_path: PathBuf,
    pub over: bool,
}

pub fn write_world(world: &World) -> Result<Vec<u8>, String> {
    let mut bytes = MAGIC.to_vec();
    bytes.extend(postcard::to_stdvec(world).map_err(|e| e.to_string())?);
    Ok(bytes)
}

pub fn read_world(bytes: &[u8]) -> Result<World, String> {
    let body = bytes.strip_prefix(MAGIC).ok_or("that isn't a CalmAdventure file of this version")?;
    postcard::from_bytes(body).map_err(|e| e.to_string())
}

impl Game {
    /// Begin a compiled story. Gives the game and its opening text.
    pub fn start(story: World, seed: u64, save_path: PathBuf) -> (Game, String) {
        let vm = Vm::new(story.clone());
        let mut game = Game { story, vm, past: Vec::new(), seed, save_path, over: false };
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
            Request::Save => {
                let written = write_world(&self.vm.world).and_then(|bytes| std::fs::write(&self.save_path, bytes).map_err(|e| e.to_string()));
                match written {
                    Ok(()) => "Saved.\n".into(),
                    Err(why) => format!("The game could not be saved: {why}.\n"),
                }
            }
            Request::Restore => {
                let read = std::fs::read(&self.save_path).map_err(|e| e.to_string()).and_then(|bytes| read_world(&bytes));
                match read {
                    Ok(world) => {
                        let before = self.vm.replace_world(world);
                        self.past.push(before);
                        "Restored.\n".into()
                    }
                    Err(why) => format!("The game could not be restored: {why}.\n"),
                }
            }
        }
    }
}
