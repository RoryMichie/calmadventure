//! Playing for another program: the part of RemGlk's protocol that a game of
//! lines needs, so that whatever plays Z-code and Glulx through it, as
//! Intfic does, plays these too. It is JSON objects both ways, one for each
//! thing that happens. There is a window for the story and one a line high
//! for the status line.
//!
//! There is one message that isn't RemGlk's, `debug`, for looking into the
//! game between turns. `debug` says what can be asked.
//!
//! An update has two things of our own as well, when there is any call for
//! them: `sounds`, a list where each is `{"file", "volume"}`, or
//! `{"stop": true}` for all that are playing, and `music`, the same or null,
//! when it is to change. The other program finds the files and plays them.

use crate::play::{Ask, Game};
use crate::vm::{Effect, Sounds};
use crate::world::{Sound, World};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::io::{BufRead, Result, Write};
use std::path::Path;
use std::rc::Rc;

const STATUS: u32 = 1;
const STORY: u32 = 2;

fn paragraph(style: &str, text: &str) -> Value {
    if text.is_empty() { json!({}) } else { json!({ "content": [{ "style": style, "text": text }] }) }
}

/// What is wanted of the player once they have been shown something.
#[derive(Clone, Copy, PartialEq)]
enum Want {
    Command,
    /// A line in the middle of a turn, for `@input`.
    Answer,
    File(Ask),
    Nothing,
}

/// The other program. The game has this as well, since `@input` talks to it
/// without the turn being over.
struct Link {
    messages: Box<dyn Iterator<Item = serde_json::Result<Value>>>,
    output: Box<dyn FnMut(&Value) -> Result<()>>,
    gen: i64,
    /// What was typed, until it has been shown after its prompt.
    typed: Option<String>,
    /// The status line as it last was. It can't be worked out during a turn.
    status: String,
    /// Shared with the game.
    sounds: Rc<RefCell<Sounds>>,
    /// The music the other program was last told of.
    music: Option<Sound>,
    /// What went wrong, after which there are no more messages.
    failed: Option<std::io::Error>,
}

impl Link {
    /// Send everything there is to show, and what is wanted next.
    fn show(&mut self, said: &str, want: Want) {
        self.gen += 1;
        let gen = self.gen;
        let mut text = Vec::new();
        if let Some(typed) = self.typed.take() {
            text.push(json!({ "append": true, "content": [{ "style": "input", "text": typed }] }));
        }
        text.extend(said.lines().map(|line| paragraph("normal", line)));
        let mut update = json!({ "type": "update", "gen": gen });
        if gen == 1 {
            update["windows"] = json!([
                { "id": STATUS, "type": "grid", "rock": 0, "gridwidth": 80, "gridheight": 1, "left": 0, "top": 0, "width": 80, "height": 1 },
                { "id": STORY, "type": "buffer", "rock": 0, "left": 0, "top": 1, "width": 80, "height": 24 },
            ]);
        }
        if let Want::File(ask) = want {
            let mode = if ask == Ask::Save { "write" } else { "read" };
            update["specialinput"] = json!({ "type": "fileref_prompt", "filemode": mode, "filetype": "save" });
        }
        if want == Want::Command {
            text.push(json!({}));
        }
        // A question can be its own prompt: "Name: " without a new line
        if want == Want::Command || want == Want::Answer && (said.is_empty() || said.ends_with('\n')) {
            text.push(paragraph("normal", ">"));
        }
        if matches!(want, Want::Command | Want::Answer) {
            update["input"] = json!([{ "id": STORY, "gen": gen, "type": "line", "maxlen": 1000 }]);
        }
        let mut status = paragraph("normal", &self.status);
        status["line"] = json!(0);
        update["content"] = json!([{ "id": STATUS, "lines": [status] }, { "id": STORY, "text": text }]);
        let sound = |sound: &Sound| json!({ "file": sound.file, "volume": sound.volume });
        let (effects, music) = {
            let mut sounds = self.sounds.borrow_mut();
            (std::mem::take(&mut sounds.effects), sounds.music.clone())
        };
        if !effects.is_empty() {
            update["sounds"] = effects.iter().map(|effect| match effect {
                Effect::Play(played) => sound(played),
                Effect::StopAll => json!({ "stop": true }),
            }).collect();
        }
        if music != self.music {
            update["music"] = music.as_ref().map_or(Value::Null, sound);
            self.music = music;
        }
        self.send(&update);
    }

    fn next(&mut self) -> Option<Value> {
        if self.failed.is_some() {
            return None;
        }
        match self.messages.next()? {
            Ok(message) => Some(message),
            Err(error) => {
                self.failed = Some(error.into());
                None
            }
        }
    }

    /// The next line typed, whatever else comes before it.
    fn line(&mut self) -> Option<String> {
        loop {
            let message = self.next()?;
            if message["type"] == "line" {
                let line = message["value"].as_str().unwrap_or("").to_string();
                self.typed = Some(line.clone());
                return Some(line);
            }
            if message["type"] == "debug" {
                self.send(&json!({ "type": "debug", "id": message["id"], "error": "The game is in the middle of a turn. Answer it first." }));
            }
        }
    }

    fn send(&mut self, message: &Value) {
        if let Err(error) = (self.output)(message) {
            self.failed = Some(error);
        }
    }
}

/// Show what a turn came to.
fn show(link: &RefCell<Link>, game: &mut Game, said: &str) {
    let status = game.status().lines().next().unwrap_or("").to_string();
    let want = match game.asking {
        Some(ask) => Want::File(ask),
        None if game.over => Want::Nothing,
        None => Want::Command,
    };
    let mut link = link.borrow_mut();
    link.status = status;
    link.show(said, want);
}

/// Play a story until it ends or there is nothing more to read.
pub fn play(story: World, seed: u64, input: impl BufRead + 'static, mut output: impl Write + 'static) -> Result<()> {
    let send = move |message: &Value| writeln!(output, "{message}").and_then(|_| output.flush());
    talk(story, seed, serde_json::Deserializer::from_reader(input).into_iter(), send)
}

/// The same, whatever way the messages come and go.
pub fn talk(story: World, seed: u64, messages: impl Iterator<Item = serde_json::Result<Value>> + 'static, send: impl FnMut(&Value) -> Result<()> + 'static) -> Result<()> {
    let link = Rc::new(RefCell::new(Link {
        messages: Box::new(messages),
        output: Box::new(send),
        gen: 0,
        typed: None,
        status: String::new(),
        sounds: Default::default(),
        music: None,
        failed: None,
    }));
    run(&link, story, seed);
    let failed = link.borrow_mut().failed.take();
    failed.map_or(Ok(()), Err)
}

fn run(link: &Rc<RefCell<Link>>, story: World, seed: u64) {
    // The game borrows the link during a turn, so nothing here can hold it
    let next = || link.borrow_mut().next();
    loop {
        match next() {
            None => return,
            Some(message) if message["type"] == "init" => break,
            Some(_) => {}
        }
    }
    let shared = link.clone();
    let reader = Box::new(move |said: &str| {
        let mut link = shared.borrow_mut();
        link.show(said, Want::Answer);
        link.line()
    });
    let sounds = link.borrow().sounds.clone();
    let (mut game, opening) = Game::start_hearing(story, seed, "".into(), Some(reader), sounds);
    game.asks = true;
    show(link, &mut game, &opening);
    while !game.over {
        let Some(message) = next() else { return };
        let value = message["value"].as_str();
        let said = match (message["type"].as_str(), game.asking) {
            (Some("line"), None) => {
                let line = value.unwrap_or("");
                link.borrow_mut().typed = Some(line.into());
                game.turn(line)
            }
            (Some("specialresponse"), Some(_)) => game.answer(value.map(Path::new)),
            (Some("debug"), _) => {
                let (mut reply, said) = game.debug(&message);
                (reply["type"], reply["id"]) = (json!("debug"), message["id"].clone());
                link.borrow_mut().send(&reply);
                // A change can set something off, or be in the status line
                match said {
                    Some(said) => said,
                    None => continue,
                }
            }
            _ => continue,
        };
        show(link, &mut game, &said);
    }
}
