//! CalmAdventure as a library for a program in another language, as Intfic
//! has it. Starting `ca` takes longer than compiling most stories does.
//!
//! A session is a thread that does what `ca` would with the same arguments.
//! Messages go in and come out as JSON, the same as those of `ca glk`, and
//! the last to come out is `{"type": "ended"}`:
//!
//! * `output` is what it said, if it wasn't playing.
//! * `error` is what went wrong, or null.
//!
//! `complete` is for an editor, and plays nothing. It is sent what
//! `complete::Asked` has, and answers each with
//! `{"type": "complete", "items": [...]}`, for as long as there are more.
//!
//! Nothing here calls the other program. It asks for the next message when
//! it likes, so it can be unloaded and loaded again while this stays.
//!
//! Text is UTF-8, with its length. A session and a text that it gave are
//! each to be closed once.

use crate::command::{load, run, what_for};
use crate::complete::Completer;
use crate::stop::{stop_by, Stopped};
use serde_json::{json, Value};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;

pub struct Session {
    /// Nothing once there is no more to send.
    input: Option<Sender<String>>,
    output: Receiver<String>,
    /// One byte for each session is never given back, so that the thread can
    /// look at it whatever has become of this.
    stop: &'static AtomicBool,
}

pub struct Text(String);

/// What a thread does, and what it said if that was all there was to it.
fn work(args: &[String], input: Receiver<String>, output: Sender<String>) -> (String, Option<String>) {
    let mut args: Vec<&str> = args.iter().map(String::as_str).collect();
    let what_for = match what_for(&mut args) {
        Ok(what_for) => what_for,
        Err(why) => return (String::new(), Some(why)),
    };
    if let ["glk", story] = args[..] {
        let played = load(story.as_ref(), what_for).and_then(|(world, _)| {
            let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |t| t.as_nanos() as u64);
            let messages = input.into_iter().map(|message| serde_json::from_str(&message));
            let send = move |message: &Value| output.send(message.to_string()).map_err(|_| std::io::ErrorKind::BrokenPipe.into());
            crate::glk::talk(world, seed, messages, send).map_err(|e| e.to_string())
        });
        return (String::new(), played.err());
    }
    if args == ["complete"] {
        let mut completer = Completer::default();
        for message in input {
            let items = match serde_json::from_str(&message) {
                Ok(asked) => completer.complete(&asked),
                Err(why) => return (String::new(), Some(format!("that isn't something to complete: {why}"))),
            };
            if output.send(json!({ "type": "complete", "items": items }).to_string()).is_err() {
                break;
            }
        }
        return Default::default();
    }
    let mut said = Vec::new();
    let done = run(&args, what_for, &mut said).unwrap_or_else(|| Err(format!("there is nothing to do called {}", args.join(" "))));
    (String::from_utf8_lossy(&said).into(), done.err())
}

fn start(args: Vec<String>) -> Option<Session> {
    let stop: &'static AtomicBool = Box::leak(Box::new(AtomicBool::new(false)));
    let (input, messages) = channel();
    let (answers, output) = channel();
    let thread = move || {
        stop_by(stop);
        let done = catch_unwind(AssertUnwindSafe(|| work(&args, messages, answers.clone())));
        let (said, error) = done.unwrap_or_else(|panic| {
            let why = if panic.is::<Stopped>() {
                "it was stopped".into()
            } else {
                let what = panic.downcast_ref::<String>().map(String::as_str).or(panic.downcast_ref::<&str>().copied());
                format!("CalmAdventure went wrong: {}", what.unwrap_or("it didn't say how"))
            };
            (String::new(), Some(why))
        });
        // Whoever asked may have gone
        answers.send(json!({ "type": "ended", "output": said, "error": error }).to_string()).ok();
    };
    std::thread::Builder::new().name("CalmAdventure".into()).stack_size(crate::STACK).spawn(thread).ok()?;
    Some(Session { input: Some(input), output, stop })
}

/// # Safety
/// There are that many bytes there.
unsafe fn text(from: *const u8, length: usize) -> Option<String> {
    if from.is_null() {
        return None;
    }
    String::from_utf8(std::slice::from_raw_parts(from, length).to_vec()).ok()
}

/// Begin a session. The arguments are a JSON list of strings. Gives null if
/// they aren't, or there can be no thread.
///
/// # Safety
/// There are that many bytes there.
#[no_mangle]
pub unsafe extern "C" fn ca_start(args: *const u8, length: usize) -> *mut Session {
    let args = text(args, length).and_then(|args| serde_json::from_str(&args).ok());
    args.and_then(start).map_or(std::ptr::null_mut(), |session| Box::into_raw(Box::new(session)))
}

/// Send a message. One that is too late goes nowhere.
///
/// # Safety
/// The session is open, and there are that many bytes there.
#[no_mangle]
pub unsafe extern "C" fn ca_send(session: *const Session, message: *const u8, length: usize) {
    if let (Some(input), Some(message)) = (&(*session).input, text(message, length)) {
        input.send(message).ok();
    }
}

/// The next message, or null if there is none after this many milliseconds,
/// or after the last. Less than 0 waits for as long as it takes.
///
/// # Safety
/// The session is open, and only one thread is asking.
#[no_mangle]
pub unsafe extern "C" fn ca_next(session: *const Session, wait: i32) -> *mut Text {
    let output = &(*session).output;
    let message = match u64::try_from(wait) {
        Ok(0) => output.try_recv().ok(),
        Ok(wait) => output.recv_timeout(Duration::from_millis(wait)).ok(),
        Err(_) => output.recv().ok(),
    };
    message.map_or(std::ptr::null_mut(), |message| Box::into_raw(Box::new(Text(message))))
}

/// Have a session end soon, whatever it is doing, unless that is waiting for
/// a message. It still says that it has.
///
/// # Safety
/// The session is open.
#[no_mangle]
pub unsafe extern "C" fn ca_stop(session: *const Session) {
    (*session).stop.store(true, Ordering::Relaxed);
}

/// End a session, and hear no more of it.
///
/// # Safety
/// The session is open, and nothing uses it after this.
#[no_mangle]
pub unsafe extern "C" fn ca_close(session: *mut Session) {
    let mut session = Box::from_raw(session);
    session.stop.store(true, Ordering::Relaxed);
    // It may only be waiting for a line
    session.input = None;
}

/// Where the bytes of a text are.
///
/// # Safety
/// The text is open.
#[no_mangle]
pub unsafe extern "C" fn ca_text(text: *const Text, length: *mut usize) -> *const u8 {
    let Text(text) = &*text;
    *length = text.len();
    text.as_ptr()
}

/// # Safety
/// The text is open, and nothing uses it after this.
#[no_mangle]
pub unsafe extern "C" fn ca_close_text(text: *mut Text) {
    drop(Box::from_raw(text));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// A session as another program would have it.
    struct Open(*mut Session);

    impl Open {
        fn new(args: &[&str]) -> Open {
            let args = json!(args).to_string();
            let session = unsafe { ca_start(args.as_ptr(), args.len()) };
            assert!(!session.is_null());
            Open(session)
        }

        fn send(&self, message: Value) {
            let message = message.to_string();
            unsafe { ca_send(self.0, message.as_ptr(), message.len()) };
        }

        fn next(&self) -> Option<Value> {
            unsafe {
                let text = ca_next(self.0, 20_000);
                if text.is_null() {
                    return None;
                }
                let mut length = 0;
                let from = ca_text(text, &mut length);
                let message = serde_json::from_slice(std::slice::from_raw_parts(from, length)).unwrap();
                ca_close_text(text);
                Some(message)
            }
        }
    }

    impl Drop for Open {
        fn drop(&mut self) {
            unsafe { ca_close(self.0) };
        }
    }

    /// A story in a folder of its own, by this name.
    fn story(name: &str, text: &str) -> String {
        let folder = std::env::temp_dir().join(format!("ca-dll-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join(format!("{name}.cas"));
        std::fs::write(&path, text).unwrap();
        path.to_str().unwrap().into()
    }

    #[test]
    fn a_story_is_built_and_played() {
        let source = story("plays", "use stdlib.cai\nThe den is a room\nplay begins here\nwhen typing \"sing\", say \"La.\"");
        let built = source.replace(".cas", ".cax");
        for extra in [None, Some("--debug"), Some("--release")] {
            let args: Vec<&str> = ["build", &source, &built].into_iter().chain(extra).collect();
            let ended = Open::new(&args).next().unwrap();
            assert_eq!(ended, json!({ "type": "ended", "output": format!("Wrote {built}.\n"), "error": null }));

            let game = Open::new(&["glk", &built]);
            game.send(json!({ "type": "init", "gen": 0 }));
            assert_eq!(game.next().unwrap()["gen"], 1);
            game.send(json!({ "type": "line", "gen": 1, "value": "sing" }));
            assert!(game.next().unwrap().to_string().contains("La."));
            game.send(json!({ "type": "line", "gen": 2, "value": "quit" }));
            assert_eq!(game.next().unwrap()["type"], "update");
            assert_eq!(game.next().unwrap(), json!({ "type": "ended", "output": "", "error": null }));
            assert!(game.next().is_none());
        }
    }

    #[test]
    fn an_editor_can_ask_again_and_again() {
        let editor = Open::new(&["complete"]);
        for (line, wanted) in [("say gol", "gold"), ("say sil", "silver")] {
            let text = format!("use ministdlib.cai\ngold is 5\nsilver is 6\n{line}");
            editor.send(json!({ "files": [{ "name": "a.cas", "path": null, "text": text }], "folder": null, "current": 0, "at": text.len() }));
            let answer = editor.next().unwrap();
            assert_eq!(answer["type"], "complete");
            assert!(answer["items"].as_array().unwrap().iter().any(|item| item["name"] == wanted && item["fits"] == true), "{answer}");
        }
        editor.send(json!({}));
        assert!(editor.next().unwrap()["error"].is_string());
    }

    #[test]
    fn what_is_wrong_is_said() {
        let source = story("wrong", "use stdlib.cai\nsay \"a\" \"b\"");
        let error = Open::new(&["check", &source]).next().unwrap()["error"].to_string();
        assert!(error.contains("wrong.cas:2: I can't read this"), "{error}");
        assert!(Open::new(&["glk", "nowhere.cax"]).next().unwrap()["error"].is_string());
        assert_eq!(Open::new(&["wobble"]).next().unwrap()["error"], "there is nothing to do called wobble");
        assert!(unsafe { ca_start("5".as_ptr(), 1) }.is_null());
    }

    /// None of these would end by itself for a very long time.
    #[test]
    fn anything_can_be_stopped() {
        let start = "use stdlib.cai\ngold is 1\ndef on and on {\n  while true, gold is 2\n}\n";
        for (name, rest) in [
            ("while", "on and on".to_string()),
            ("nested", "while true {\n  if gold is 5, say 1\n}".into()),
            ("repeat", "repeat 900000 times, repeat 900000 times, gold is 2".into()),
            ("deep", format!("say {}1", "1 + ".repeat(3000))),
            ("quotes", format!("say {}1{}", "\"[".repeat(400), "]\"".repeat(400))),
        ] {
            let session = Open::new(&["check", &story(name, &format!("{start}{rest}"))]);
            std::thread::sleep(Duration::from_millis(300));
            assert!(unsafe { ca_next(session.0, 0) }.is_null(), "{name} was over already");
            let began = Instant::now();
            unsafe { ca_stop(session.0) };
            assert_eq!(session.next().unwrap_or_else(|| panic!("{name} went on"))["error"], "it was stopped", "{name}");
            assert!(began.elapsed() < Duration::from_secs(2), "{name} took {:?}", began.elapsed());
        }
    }
}
