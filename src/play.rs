//! A game in progress, for whatever is showing it: a console, a test, or
//! Intfic by way of `glk`. Undo, restart, save and restore are the host's, and all are
//! a matter of which `World` is current.

use crate::debug::Debugger;
use crate::file::{read_world, write_save};
use crate::vm::{Outcome, Reader, Request, Signal, Sounds, Vm};
use crate::world::World;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

const MAX_UNDO: usize = 200;

pub struct Game {
    pub(crate) story: World,
    pub(crate) vm: Vm,
    /// The world as it was before each turn.
    past: Vec<World>,
    pub(crate) seed: u64,
    save_path: PathBuf,
    pub over: bool,
    /// Whether what shows the game will be asked which file to use. If not,
    /// saves all go to one.
    pub asks: bool,
    /// What a file is wanted for, until `answer` gives one.
    pub asking: Option<Ask>,
    pub(crate) last: Turn,
    pub(crate) debugger: Debugger,
}

/// The last turn, for playing over again to see how it went.
pub(crate) struct Turn {
    pub before: World,
    /// Nothing for the beginning of play.
    pub line: Option<String>,
    /// What `@input` was given during it.
    pub heard: Rc<RefCell<Vec<Option<String>>>>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Ask {
    Save,
    Restore,
}

impl Game {
    /// Begin a compiled story. Gives the game and its opening text.
    pub fn start(story: World, seed: u64, save_path: PathBuf) -> (Game, String) {
        Game::start_reading(story, seed, save_path, None)
    }

    /// The same, with a way for `@input` to get a line during a turn.
    pub fn start_reading(story: World, seed: u64, save_path: PathBuf, reader: Option<Reader>) -> (Game, String) {
        Game::start_hearing(story, seed, save_path, reader, Default::default())
    }

    /// The same, for a host that plays sounds. It finds them here whenever
    /// it is given something to show.
    pub fn start_hearing(story: World, seed: u64, save_path: PathBuf, reader: Option<Reader>, sounds: Rc<RefCell<Sounds>>) -> (Game, String) {
        let mut vm = Vm::new(story.clone());
        vm.sounds = sounds;
        let heard = Rc::new(RefCell::new(Vec::new()));
        let kept = heard.clone();
        vm.reader = reader.map(|mut reader| -> Reader {
            Box::new(move |said| {
                let line = reader(said);
                kept.borrow_mut().push(line.clone());
                line
            })
        });
        let seed = if story.fixed_dice { 1 } else { seed };
        let last = Turn { before: story.clone(), line: None, heard };
        let mut game = Game { story, vm, past: Vec::new(), seed, save_path, over: false, asks: false, asking: None, last, debugger: Debugger::default() };
        let result = game.vm.start(seed);
        let text = game.finish(result);
        (game, text)
    }

    pub fn turn(&mut self, line: &str) -> String {
        let before = self.vm.world.clone();
        self.began(before.clone(), Some(line.into()));
        self.vm.turned = false;
        let result = self.vm.turn(line);
        if self.vm.turned && !matches!(result, Err(Signal::Host(_))) {
            self.keep(before);
        }
        self.finish(result)
    }

    /// Note how a turn begins, or a new game.
    fn began(&mut self, before: World, line: Option<String>) {
        (self.last.before, self.last.line) = (before, line);
        self.last.heard.borrow_mut().clear();
        self.debugger.new_turn();
    }

    /// Have undo go back to this.
    pub(crate) fn keep(&mut self, before: World) {
        self.past.push(before);
        if self.past.len() > MAX_UNDO {
            self.past.remove(0);
        }
    }

    pub(crate) fn finish(&mut self, result: Outcome) -> String {
        match result {
            Ok(_) | Err(Signal::Stop | Signal::Return(..)) => {}
            Err(Signal::Fault(message)) => self.vm.out.push_str(&format!("[Something is wrong with this story: {message}]\n")),
            Err(Signal::Host(request)) => {
                let answer = self.request(request);
                self.vm.out.push_str(&answer);
            }
        }
        self.vm.sounds.borrow_mut().music = self.vm.world.music.clone();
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
                let (reader, sounds) = (self.vm.reader.take(), self.vm.sounds.clone());
                self.vm = Vm::new(self.story.clone());
                (self.vm.reader, self.vm.sounds) = (reader, sounds);
                self.past.clear();
                self.began(self.story.clone(), None);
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
            (Ask::Save, Some(path)) => write_save(&self.vm.world).and_then(|bytes| std::fs::write(path, bytes).map_err(|e| e.to_string())),
            (Ask::Restore, Some(path)) => std::fs::read(path).map_err(|e| e.to_string()).and_then(|bytes| read_world(&bytes)).and_then(|world| {
                if world.story != self.story.story {
                    return Err("it was saved in another story, or before this one was changed".into());
                }
                let before = self.vm.replace_world(world);
                self.past.push(before);
                self.vm.sounds.borrow_mut().music = self.vm.world.music.clone();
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
