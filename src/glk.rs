//! Playing for another program: the part of RemGlk's protocol that a game of
//! lines needs, so that whatever plays Z-code and Glulx through it, as
//! Intfic does, plays these too. It is JSON objects both ways, one for each
//! thing that happens. There is a window for the story and one a line high
//! for the status line.

use crate::play::{Ask, Game};
use crate::world::World;
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::Path;

const STATUS: u32 = 1;
const STORY: u32 = 2;

fn paragraph(style: &str, text: &str) -> Value {
    if text.is_empty() { json!({}) } else { json!({ "content": [{ "style": style, "text": text }] }) }
}

struct Session {
    game: Game,
    gen: i64,
}

impl Session {
    /// Everything there is to show, and what is wanted next. What the
    /// player typed goes on the end of the prompt it answers.
    fn update(&mut self, typed: Option<&str>, said: &str) -> Value {
        self.gen += 1;
        let gen = self.gen;
        let mut text = Vec::new();
        if let Some(typed) = typed {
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
        if let Some(ask) = self.game.asking {
            let mode = if ask == Ask::Save { "write" } else { "read" };
            update["specialinput"] = json!({ "type": "fileref_prompt", "filemode": mode, "filetype": "save" });
        } else if !self.game.over {
            text.push(json!({}));
            text.push(paragraph("normal", ">"));
            update["input"] = json!([{ "id": STORY, "gen": gen, "type": "line", "maxlen": 1000 }]);
        }
        let mut status = paragraph("normal", self.game.status().lines().next().unwrap_or(""));
        status["line"] = json!(0);
        update["content"] = json!([{ "id": STATUS, "lines": [status] }, { "id": STORY, "text": text }]);
        update
    }

    /// The answer to one message, if it is one that has an answer.
    fn answer(&mut self, message: &Value) -> Option<Value> {
        let value = message["value"].as_str();
        match (message["type"].as_str()?, self.game.asking) {
            ("line", None) => {
                let line = value.unwrap_or("");
                let said = self.game.turn(line);
                Some(self.update(Some(line), &said))
            }
            ("specialresponse", Some(_)) => {
                let said = self.game.answer(value.map(Path::new));
                Some(self.update(None, &said))
            }
            _ => None,
        }
    }
}

/// Play a story until it ends or there is nothing more to read.
pub fn play(story: World, seed: u64, input: impl BufRead, mut output: impl Write) -> std::io::Result<()> {
    let mut story = Some(story);
    let mut session: Option<Session> = None;
    for message in serde_json::Deserializer::from_reader(input).into_iter::<Value>() {
        let message = message?;
        let answer = match &mut session {
            Some(session) => session.answer(&message),
            None if message["type"] == "init" => story.take().map(|story| {
                let (mut game, opening) = Game::start(story, seed, "".into());
                game.asks = true;
                let begun = session.insert(Session { game, gen: 0 });
                begun.update(None, &opening)
            }),
            None => None,
        };
        if let Some(answer) = answer {
            writeln!(output, "{answer}")?;
            output.flush()?;
        }
        if session.as_ref().is_some_and(|s| s.game.over) {
            break;
        }
    }
    Ok(())
}
