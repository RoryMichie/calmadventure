//! Looking into a game as it is played, and changing it.

use calmadventure::file::{read_world, write_save};
use calmadventure::pack::{pack, whole};
use calmadventure::play::Game;
use calmadventure::vm::Vm;
use calmadventure::with_stack;
use calmadventure::world::World;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;

const STORY: &str = r#"use stdlib.cai
gold is 2
names is ["Ann", "20", 3]
who is a text
health is a property of people
liking relates many people to many people

The den is a room
play begins here
The attic is a room
The attic is up of the den
The lamp is an item in the den
description "It has [gold] coins' worth of oil."
the lamp is also called "lantern"
The box is a container in the den
Bob is a person in the den
Bob's health is 10
Ann is a person in the attic

when typing "ask" {
  who is @input()
  say "Hello, [who]. [a random number from 1 to 1000000]"
}
when typing "break", say 1 / 0
when gold becomes 0, say "You're broke."
when gold becomes 13, say 1 / 0
when Bob's health becomes 0, player.win
"#;

/// Something being debugged. `at` takes the beginnings of the lines on the
/// way to a node.
struct Debugging(Game);

impl Debugging {
    fn new(source: &str, make: fn(World) -> World) -> Debugging {
        let mut vm = Vm::default();
        vm.compile_text(source, "test.cas").unwrap_or_else(|e| panic!("{}", e.join("\n")));
        let world = read_world(&write_save(&make(vm.world)).unwrap()).unwrap();
        Debugging(Game::start_reading(world, 7, "unused.sav".into(), Some(Box::new(|_| Some("Viv".into())))).0)
    }

    fn ask(&mut self, asked: Value) -> Value {
        self.0.debug(&asked).0
    }

    fn open(&mut self, key: &str) -> Vec<Value> {
        self.ask(json!({ "open": key }))["nodes"].as_array().unwrap().clone()
    }

    fn at(&mut self, path: &[&str]) -> String {
        path.iter().fold("root".to_string(), |key, name| {
            let nodes = self.open(&key);
            let found = nodes.iter().find(|node| node["text"].as_str().unwrap().starts_with(name));
            found.unwrap_or_else(|| panic!("no {name} in {nodes:?}"))["key"].as_str().unwrap().to_string()
        })
    }

    fn texts(&mut self, key: &str) -> Vec<String> {
        self.open(key).iter().map(|node| node["text"].as_str().unwrap().to_string()).collect()
    }

    /// The line of whatever is at a path.
    fn line(&mut self, path: &[&str]) -> String {
        let (last, before) = path.split_last().unwrap();
        let key = self.at(before);
        self.texts(&key).into_iter().find(|text| text.starts_with(last)).unwrap_or_default()
    }

    /// Give a node a value, and give its new line, or why not, and what was
    /// said.
    fn set(&mut self, path: &[&str], to: &str, value: &str) -> (String, Option<String>) {
        let key = self.at(path);
        let (reply, said) = self.0.debug(&json!({ "set": key, "as": to, "value": value }));
        (reply.get("text").or(reply.get("error")).unwrap().as_str().unwrap().into(), said)
    }
}

const BOB: [&str; 5] = ["entity", "item", "gen-actor", "person", "Bob"];
const LAMP: [&str; 3] = ["entity", "item", "lamp"];

fn below<'a>(path: &[&'a str], more: &'a str) -> Vec<&'a str> {
    path.iter().copied().chain([more]).collect()
}

fn debugging(work: impl FnOnce(&mut Debugging) + Send + 'static) {
    with_stack(move || work(&mut Debugging::new(STORY, whole)));
}

#[test]
fn everything_is_in_the_tree() {
    debugging(|game| {
        assert_eq!(game.texts("root"), ["variable pile", "entity", "event", "pattern pile"]);
        assert_eq!(game.line(&["variable pile","gold"]), "gold, number, 2");
        assert_eq!(game.line(&["variable pile","names"]), "names, list, Ann, 20, 3");
        assert_eq!(game.line(&below(&BOB, "health")), "health, number, 10");
        assert_eq!(game.line(&below(&BOB, "pronouns")), "pronouns, template, they, from person");
        assert_eq!(game.line(&below(&LAMP, "description")), "description, template, It has [gold] coins' worth of oil.");
        assert_eq!(game.line(&[&below(&LAMP, "description")[..], &["now"]].concat()), "now, text, It has 2 coins' worth of oil.");
        assert_eq!(game.line(&below(&LAMP, "also called")), "also called, lantern");
        // A thing is inside whatever has it, and so on for ever
        let round = ["entity", "room", "den", "contents", "lamp", "location", "contents", "lamp", "location", "up"];
        assert_eq!(game.line(&round), "up, object, attic");
        // and so is a pattern
        let pile = ["pattern pile", "phrase", "(x) + (y)", "x, hole, phrase", "(x) * (y)", "y, hole, phrase", "if (test: question) (body: tail using test),"];
        assert!(unnumbered(&game.line(&pile)).ends_with(", kernel.cai"));
        let things = game.at(&["pattern pile", "command", "examine", "item, hole, visible"]);
        assert_eq!(game.texts(&things), ["player", "lamp", "box", "Bob"]);
    });
}

#[test]
fn things_can_be_changed() {
    debugging(|game| {
        let gold = ["variable pile","gold"];
        assert_eq!(game.set(&gold, "automatic", "5"), ("gold, number, 5".into(), Some(String::new())));
        // Nothing happens if it is as it was
        assert_eq!(game.set(&gold, "automatic", "5").1, None);
        assert_eq!(game.set(&gold, "automatic", "0").1.unwrap(), "You're broke.\n");
        assert_eq!(game.0.turn("undo"), "Undone.\n");
        assert_eq!(game.line(&gold), "gold, number, 5");
        assert_eq!(game.set(&gold, "text", "5").0, "gold, text, 5");
        assert_eq!(game.set(&gold, "automatic", "6").0, "gold, text, 6");
        assert_eq!(game.set(&gold, "number", "six"), ("six isn't a whole number.".into(), None));
        assert_eq!(game.set(&gold, "expression", "2 * 3 + 1").0, "gold, number, 7");
        assert!(game.set(&gold, "expression", "2 * wibble").0.starts_with("I can't read this from \"wibble\""));
        // If what it sets off goes wrong, it never was
        assert!(game.set(&gold, "number", "13").0.starts_with("You can't divide by zero"));
        assert_eq!(game.line(&gold), "gold, number, 7");

        // Both ends of a relation stay in step
        let location = below(&LAMP, "location");
        assert_eq!(game.set(&location, "automatic", "The Box").0, "location, object, box");
        assert_eq!(game.line(&["entity", "item", "container", "box", "contents"]), "contents, list, lamp");
        assert_eq!(game.set(&location, "automatic", "the moon").0, "There is nothing called the moon.");
        assert_eq!(game.set(&location, "number", "4").0, "This can't be a number here.");
        assert!(game.set(&["entity", "item", "container", "box", "location"], "object", "box").0.contains("can't lead back to itself"));
        assert_eq!(game.set(&["entity", "item", "container", "box", "contents", "lamp"], "nothing", "").0, "1, gone");
        assert_eq!(game.line(&[&LAMP[..], &["not set", "location"]].concat()), "location, nothing");
        assert_eq!(game.set(&[&BOB[..], &["not set", "liking"]].concat(), "automatic", "Ann, player").0, "liking, list, Ann, player");

        // An untouched item of a list stays what it was
        let names = ["variable pile","names"];
        let key = game.at(&names);
        assert_eq!(game.ask(json!({ "edit": key }))["text"], "Ann\n20\n3");
        assert_eq!(game.set(&names, "automatic", "Ann\n20\n4\ntrue").0, "names, list, Ann, 20, 4, true");
        let types: Vec<String> = game.texts(&key).iter().map(|text| text.split(',').next().unwrap().to_string()).collect();
        assert_eq!(types, ["template", "template", "number", "bool"]);

        let description = below(&LAMP, "description");
        let key = game.at(&description);
        assert_eq!(game.ask(json!({ "edit": key }))["is"], "template");
        assert_eq!(game.set(&description, "automatic", "Worth [gold + 1][if gold is 7, \", at 'least'\"].").0, "description, template, Worth [gold + 1][if gold is 7, \", at 'least'\"].");
        assert_eq!(game.line(&[&description[..], &["now"]].concat()), "now, text, Worth 8, at 'least'.");
        // What is only itself is still only itself when it is read again
        let bracketed = r#"A \[gold] \"lamp\" \\ [gold]."#;
        assert_eq!(game.set(&description, "automatic", bracketed).0, format!("description, template, {bracketed}"));
        assert_eq!(game.ask(json!({ "edit": key }))["text"], bracketed);
        assert_eq!(game.line(&[&description[..], &["now"]].concat()), r#"now, text, A [gold] "lamp" \ 7."#);

        assert!(game.set(&below(&BOB, "health"), "automatic", "0").1.unwrap().contains("You have won"));
    });
}

#[test]
fn the_last_turn_can_be_gone_over() {
    debugging(|game| {
        assert_eq!(game.texts("turn"), ["working out what it means", "doing it"]);
        let said = game.0.turn("ask");
        let number = said.trim().strip_prefix("Hello, Viv. ").unwrap().to_string();
        let mut found = HashMap::new();
        game.all("turn", &mut found);
        // The same answer was given again, and the dice fell the same way
        let has = |what: &dyn Fn(&str) -> bool| assert!(found.values().any(|text| what(text)), "{found:#?}");
        has(&|text| text == "@input, returned \"Viv\"");
        has(&|text| text.starts_with("a random number from 1 to 1000000, returned ") && text.contains(&number));
        has(&|text| text.starts_with("say "));
        // Its command is a deployment, with holes, and with what it deployed
        let turn = game.open("turn")[1]["key"].as_str().unwrap().to_string();
        let command = game.open(&turn)[0].clone();
        assert_eq!(unnumbered(command["text"].as_str().unwrap()), "ask, returned true, commands.cai");
        let command = command["key"].as_str().unwrap();
        assert_eq!(game.texts(command), ["holes", "deployed"]);
        let inside: Vec<String> = game.open(command).iter().map(|node| node["key"].as_str().unwrap().into()).collect();
        assert_eq!(game.texts(&inside[0]), ["line: ask"]);
        let deployed = game.texts(&inside[1]);
        assert_eq!(deployed.iter().map(|text| unnumbered(text)).collect::<Vec<_>>(), ["obey ask, returned true, parser.cai"]);
        // and that made no difference to the game
        assert!(game.0.turn("ask").contains("Viv"));

        assert!(game.0.turn("break").contains("divide by zero"));
        let doing = game.open("turn")[1]["key"].as_str().unwrap().to_string();
        assert!(game.texts(&doing)[0].contains("goes wrong: you can't divide by zero"));
    });
}

/// A line of the tree without the line number it ends with. Those of the
/// library change whenever it does, so nothing here or in the book has them.
fn unnumbered(text: &str) -> &str {
    match text.rsplit_once(" line ") {
        Some((before, number)) if number.parse::<usize>().is_ok() => before,
        _ => text,
    }
}

/// The chapter on the debugger has some of the log in it, without the line
/// numbers.
#[test]
fn the_book_has_the_log_as_it_is() {
    with_stack(|| {
        let chapter = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/book/machine.txt")).unwrap().replace("\r\n", "\n");
        let (_, rest) = chapter.split_once("** The Debugger\n").unwrap();
        let (_, rest) = rest.split_once("```cas\n").unwrap();
        let (story, rest) = rest.split_once("```\n```play\n").unwrap();
        let (played, rest) = rest.split_once("```\n").unwrap();
        let mut game = Debugging::new(story, whole);
        for line in played.lines().filter_map(|line| line.strip_prefix('>')) {
            game.0.turn(line);
        }
        let mut found = HashMap::new();
        game.all("turn", &mut found);
        let told: Vec<&str> = rest.lines().filter(|line| line.contains(", ") && line.ends_with(".cai")).collect();
        assert!(told.len() > 5);
        for line in told {
            let what = line.rsplit_once(',').unwrap().0;
            let near: Vec<&String> = found.values().filter(|text| text.starts_with(what)).collect();
            assert!(near.iter().any(|text| unnumbered(text) == line), "the book has \"{line}\", and the log has {near:#?}");
        }
    });
}

impl Debugging {
    /// Everything in the tree from a key. A deployment is among the opcodes
    /// as well, so the same key can be met by many ways.
    fn all(&mut self, key: &str, found: &mut HashMap<String, String>) {
        for node in self.open(key) {
            let key = node["key"].as_str().unwrap();
            if found.insert(key.into(), node["text"].as_str().unwrap().into()).is_none() {
                self.all(key, found);
            }
        }
    }

    /// The texts on the way to what is found from a place.
    fn find(&mut self, from: &[&str], text: &str, nth: usize) -> Vec<String> {
        let among: Vec<Value> = self.open("root").iter().map(|node| node["key"].clone()).collect();
        let way: Vec<String> = (1..=from.len()).map(|length| self.at(&from[..length])).collect();
        let reply = self.ask(json!({ "find": text, "among": among, "way": way, "nth": nth }));
        let mut nodes = self.open("root");
        let mut texts = Vec::new();
        for (index, key) in reply["way"].as_array().unwrap().iter().enumerate() {
            texts.push(nodes.iter().find(|node| node["key"] == *key).unwrap()["text"].as_str().unwrap().into());
            nodes = reply["levels"][index].as_array().cloned().unwrap_or_default();
        }
        texts
    }
}

#[test]
fn typing_finds_what_is_closest() {
    debugging(|game| {
        let last = |way: Vec<String>| way.last().cloned().unwrap_or_default();
        // Beside it, then inside it, then inside the others
        assert_eq!(game.find(&LAMP, "b", 0), ["entity", "item", "container", "box"]);
        assert_eq!(game.find(&LAMP, "loc", 0), ["entity", "item", "lamp", "location, object, den"]);
        // Further out, and into what nobody has opened
        assert_eq!(game.find(&LAMP, "gold", 0), ["variable pile", "gold, number, 2"]);
        assert_eq!(game.find(&["variable pile", "gold"], "HEALTH", 0), ["entity", "item", "gen-actor", "person", "Bob", "health, number, 10"]);
        assert!(last(game.find(&["variable pile"], "take/get (", 0)).starts_with("take/get (item: each ground)"));
        // Another thing is followed only from where it is referred to, and
        // what is beside it counts even where the tree has gone round
        let location = below(&LAMP, "location");
        assert_eq!(game.find(&location, "contents", 0), ["entity", "item", "lamp", "location, object, den", "contents, list, player, lamp, box, Bob"]);
        let round = [&location[..], &["contents", "lamp", "description"]].concat();
        assert_eq!(game.find(&round, "location", 0)[4..], ["contents, list, player, lamp, box, Bob", "lamp", "location, object, den"]);
        // A letter goes on to another, and more than one can stay
        assert_ne!(last(game.find(&LAMP, "l", 0)), "lamp");
        assert_eq!(game.find(&LAMP, "la", 0), ["entity", "item", "lamp"]);
        // Each once, and then the first again
        let mut met = HashSet::new();
        let first = game.find(&LAMP, "health", 0);
        let count = (0..50).take_while(|nth| {
            let way = game.find(&LAMP, "health", *nth);
            *nth == 0 || way != first && met.insert(way)
        }).count();
        assert!((1..50).contains(&count));
        assert_eq!(game.find(&LAMP, "health", count), first);
        assert!(game.find(&LAMP, "wibble", 0).is_empty());
        assert_eq!(game.ask(json!({ "find": "l", "among": ["nowhere"], "way": [] }))["error"], "There is no such place.");
    });
}

#[test]
fn a_line_can_be_tried() {
    debugging(|game| {
        let read = |game: &mut Debugging, line: &str| -> Vec<(String, Vec<String>)> {
            let nodes = game.ask(json!({ "read": line }))["nodes"].as_array().unwrap().clone();
            nodes.iter().map(|node| (node["text"].as_str().unwrap().into(), game.texts(node["key"].as_str().unwrap()))).collect()
        };
        let take = read(game, "take the lantern");
        assert_eq!(take[0], ("Read as take lamp".into(), vec!["pattern, take/get (item: each ground)".into(), "item: lamp".into()]));
        let put = read(game, "put lamp");
        assert_eq!(put[0].0, "Nothing reads this");
        assert!(put[1].1.contains(&"put down (item: each held): stopped at \"lamp\", and wanted down".into()), "{put:?}");
        assert!(put[1].1.iter().any(|text| text.starts_with("put (item: each held) on/onto (box: reachable): stopped at \"lamp\", and wanted something in held")), "{put:?}");
        // None of it happened
        assert_eq!(game.line(&below(&LAMP, "location")), "location, object, den");
        assert_eq!(game.line(&["variable pile","turns"]), "turns, number, 0");
    });
}

impl Debugging {
    /// Run a line in a group, and give what it returned, or why it couldn't
    /// be run, and what was said.
    fn execute(&mut self, group: &str, line: &str) -> (String, String) {
        let (reply, said) = self.0.debug(&json!({ "execute": line, "group": group }));
        let text = reply.get("text").or(reply.get("error")).unwrap().as_str().unwrap();
        assert_eq!(reply["said"] == true, said.as_ref().is_some_and(|said| !said.is_empty()));
        (text.into(), said.unwrap_or_default())
    }
}

#[test]
fn a_line_can_be_run_in_any_group() {
    debugging(|game| {
        let nothing = String::new;
        let groups = game.ask(json!({ "groups": true }));
        let names: Vec<&str> = groups["groups"].as_array().unwrap().iter().map(|name| name.as_str().unwrap()).collect();
        assert_eq!(names[..2], ["phrase + declaration", "phrase"]);
        assert!(["always", "command", "root"].iter().all(|name| names.contains(name)), "{names:?}");
        assert_eq!(groups["whole"], true);

        // Ordinary code, as a statement
        assert_eq!(game.execute("phrase", "2 + 3 * 4"), ("number, 14".into(), nothing()));
        assert_eq!(game.execute("phrase", "all items in the den").0, "list, player, lamp, box, Bob");
        assert_eq!(game.execute("phrase", "say \"Hi. [gold]\""), (nothing(), "Hi. 2\n".into()));
        assert_eq!(game.0.turn("undo"), "There is nothing to undo.\n");
        assert_eq!(game.execute("phrase", "gold is 5").1, "");
        assert_eq!(game.line(&["variable pile", "gold"]), "gold, number, 5");
        assert_eq!(game.execute("phrase", "gold is 0").1, "You're broke.\n");
        assert_eq!(game.0.turn("undo"), "Undone.\n");
        assert_eq!(game.line(&["variable pile", "gold"]), "gold, number, 5");
        let block = "for each item in the den (x) {x is in the attic}";
        assert_eq!(game.execute("phrase", block).1, "");
        assert_eq!(game.line(&below(&LAMP, "location")), "location, object, attic");
        assert_eq!(game.0.turn("undo"), "Undone.\n");

        // What goes wrong never was
        assert!(game.execute("phrase", "if gold is 5 {\n gold is 9\n say 1 / 0\n}").0.starts_with("You can't divide by zero"));
        assert!(game.execute("phrase", "gold is 13").0.starts_with("You can't divide by zero"));
        assert_eq!(game.line(&["variable pile", "gold"]), "gold, number, 5");
        assert_eq!(game.execute("phrase", "wibble"), ("I can't read this from \"wibble\".".into(), nothing()));
        assert_eq!(game.execute("wibble", "look"), ("There is no group called wibble.".into(), nothing()));

        // A command by itself is no turn, and with its signal it is
        assert_eq!(game.execute("command", "take the lantern").1, "Taken.\n");
        assert_eq!(game.line(&["variable pile", "turns"]), "turns, number, 0");
        assert_eq!(game.execute("always", "undo").1, "Undone.\n");
        assert_eq!(game.line(&below(&LAMP, "location")), "location, object, den");
        assert_eq!(game.execute("root", "#command-start take the lamp #command-end").1, "Taken.\n");
        assert_eq!(game.line(&["variable pile", "turns"]), "turns, number, 1");
        let again = game.execute("root", "#command-start take the lamp #command-end").0;
        assert!(again.starts_with("I can't read this from ") && !again.contains("metacharacter"), "{again}");
        assert_eq!(game.0.turn("drop lamp"), "Dropped.\n");
        assert!(game.execute("command", "gold is 5").0.starts_with("I can't read this from \"gold is 5\". Expected "));
        assert_eq!(game.execute("number", "twenty-one").0, "number, 21");
    });
    // A story to play has no ordinary code left to read a line with
    with_stack(|| {
        let mut game = Debugging::new(STORY, |world| pack(world, false));
        assert!(!game.ask(json!({ "groups": true }))["groups"].as_array().unwrap().contains(&json!("phrase")));
        assert_eq!(game.execute("phrase", "gold is 5").0, "This story was compiled without debug tools, so it can't read any code.");
        assert_eq!(game.execute("command", "take lamp").1, "Taken.\n");
    });
}

/// The first choice is for anything that source can have in it.
#[test]
fn a_line_of_source_can_be_tried() {
    let source = "phrase + declaration";
    debugging(|game| {
        let nothing = || (String::new(), String::new());
        // Ordinary code is as it is in "phrase"
        assert_eq!(game.execute(source, "2 + 3 * 4"), ("number, 14".into(), String::new()));
        assert_eq!(game.execute(source, "say \"Hi. [gold]\""), (String::new(), "Hi. 2\n".into()));
        assert_eq!(game.0.turn("undo"), "There is nothing to undo.\n");

        // New things, variables and patterns, for this and for the player
        assert_eq!(game.execute(source, "The brick is an item in the den").0, "object, brick");
        assert_eq!(game.0.turn("take brick"), "Taken.\n");
        assert_eq!(game.execute(source, "silver is 3"), nothing());
        assert_eq!(game.execute(source, "silver + 1").0, "number, 4");
        assert_eq!(game.execute(source, "def doubled (x) = x * 2"), nothing());
        assert_eq!(game.execute(source, "doubled silver").0, "number, 6");
        assert_eq!(game.execute(source, "when typing \"hum\", say \"Hmm.\""), nothing());
        assert_eq!(game.0.turn("hum"), "Hmm.\n");
        // All at once, and in any order, as source can be
        assert_eq!(game.execute(source, "say tripled 5\ndef tripled (x) = x * 3").1, "15\n");

        // Something new is set up as the rest were when play began, once,
        // and a class isn't
        assert_eq!(game.execute(source, "weight is a property\ngem is a subclass of item\ngem's weight is 0\ndef initialize (x) when x is a gem = its weight += 7\nThe opal is a gem in the den"), ("object, opal".into(), String::new()));
        assert_eq!(game.execute(source, "opal's weight").0, "number, 7");
        assert_eq!(game.execute(source, "gem's weight").0, "number, 0");
        assert_eq!(game.execute(source, "(a new gem)'s weight").0, "number, 7");
        assert_eq!(game.execute(source, "The ruby is a gem in the den\nThe agate is a gem in the den\nits weight is 1").0, "");
        assert_eq!(game.execute(source, "[ruby's weight, agate's weight, opal's weight]").0, "list, 7, 8, 7");

        // Undo takes back a pattern, and a version of one
        assert_eq!(game.execute(source, "replace def doubled (x) = x * 20"), nothing());
        assert_eq!(game.execute(source, "doubled silver").0, "number, 60");
        assert_eq!(game.0.turn("undo"), "Undone.\n");
        assert_eq!(game.execute(source, "doubled silver").0, "number, 6");
        assert_eq!(game.execute(source, "def doubled (x) when x is 3 = 0"), nothing());
        assert_eq!(game.execute(source, "doubled silver").0, "number, 0");
        assert_eq!(game.0.turn("undo"), "Undone.\n");
        assert_eq!(game.execute(source, "doubled silver").0, "number, 6");

        // What goes wrong never was, and says so at once
        assert_eq!(game.execute(source, "wibble"), ("I can't read this from \"wibble\".".into(), String::new()));
        assert!(game.execute(source, "def broken = wibble wobble").0.starts_with("I can't read this from \"wibble"));
        assert!(game.execute(source, "broken").0.starts_with("I can't read this"));
        assert!(game.execute(source, "def doubled (x) = 1").0.contains("is already defined"));
        assert!(game.execute(source, "copper is 1\nsay 1 / 0").0.starts_with("You can't divide by zero"));
        assert!(game.execute(source, "say copper").0.starts_with("I can't read this"));
        assert_eq!(game.execute(source, "doubled silver").0, "number, 6");
    });
    with_stack(|| {
        let mut game = Debugging::new(STORY, |world| pack(world, false));
        assert_eq!(game.execute(source, "gold is 5").0, "This story was compiled without debug tools, so it can't read any code.");
    });
}

#[test]
fn what_nearly_won_says_why_it_lost() {
    with_stack(|| {
        let story = "use stdlib.cai\nThe den is a room\nplay begins here\nThe lamp is an item in the den\nwhen typing \"rub lamp\", say \"one\"\nwhen typing \"rub [x: visible]\", say \"any\"\nwhen typing \"look\", say \"mine\"";
        let mut game = Debugging::new(story, |world| pack(world, false));
        for (line, said, why) in [
            ("rub lamp", "one\n", "rub (x: visible): the other has fewer objects in its holes, 0 to 1"),
            ("look", "mine\n", "look/l: the other is newer"),
        ] {
            assert_eq!(game.0.turn(line), said);
            let nodes = game.ask(json!({ "read": line }))["nodes"].as_array().unwrap().clone();
            assert_eq!(nodes[1]["text"], "Fits too, but loses");
            let lost = game.texts(nodes[1]["key"].as_str().unwrap());
            assert_eq!(lost, [why]);
        }
    });
}

/// Whatever a story is built for, there is nowhere in its tree that can't
/// be gone to.
#[test]
fn nowhere_in_the_tree_is_a_trap() {
    let makes: [fn(World) -> World; 3] = [whole, |world| pack(world, false), |world| pack(world, true)];
    std::thread::scope(|scope| {
        for (index, make) in makes.into_iter().enumerate() {
            scope.spawn(move || {
                with_stack(move || {
                    let mut game = Debugging::new(STORY, make);
                    assert_eq!(game.ask(json!({ "open": "root" }))["whole"], index == 0);
                    game.0.turn("take lamp");
                    let mut left: VecDeque<String> = ["root".to_string(), "turn".to_string()].into();
                    let mut met: HashSet<String> = HashSet::new();
                    while let Some(key) = left.pop_front() {
                        for node in game.open(&key) {
                            let (key, text) = (node["key"].as_str().unwrap(), node["text"].as_str().unwrap());
                            assert!(!text.trim().is_empty(), "{key} has nothing to say");
                            // What code comes to can hold things that hold it
                            if key.len() < 200 && met.insert(key.into()) {
                                left.push_back(key.into());
                                let edit = game.ask(json!({ "edit": key }));
                                assert!(node["edits"] == true || edit["error"].is_string(), "{key}: {edit}");
                            }
                        }
                    }
                    assert!(met.len() > 300, "only {}", met.len());
                    // One from another game, or from nowhere
                    for key in [r#"{"Thing":9999}"#, r#"{"Held":[9999,1]}"#, r#"{"Pattern":99999}"#, r#"{"Hole":[1,99]}"#, r#"{"Event":999999}"#, r#"{"Holes":999999}"#, r#"{"Filled":[1,99]}"#, r#"{"Deployed":999999}"#, r#"{"Opcodes":999999}"#,
                        r#"{"Group":"wibble"}"#, r#"{"Item":[{"Variable":0},4]}"#, r#"{"Variable":999}"#, r#"{"Line":77}"#, r#"{"Class":999}"#, r#"{"Deploys":99999}"#, r#"{"Held":[1,99999]}"#] {
                        game.open(key);
                        game.ask(json!({ "edit": key }));
                        game.ask(json!({ "set": key, "as": "number", "value": "1" }));
                    }
                    assert!(game.ask(json!({ "open": "wibble" }))["error"].is_string());
                    assert!(game.ask(json!({ "dance": true }))["error"].is_string());
                    assert_eq!(game.0.turn("drop lamp"), "Dropped.\n");
                });
            });
        }
    });
}

#[derive(Clone, Default)]
struct Written(Rc<RefCell<Vec<u8>>>);

impl std::io::Write for Written {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.borrow_mut().extend(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn it_can_be_done_from_another_program() {
    with_stack(|| {
        let mut game = Debugging::new(STORY, whole);
        let gold = game.at(&["variable pile","gold"]);
        let line = |text: &str| json!({ "type": "line", "gen": 1, "window": 2, "value": text });
        let messages = [
            json!({ "type": "init", "gen": 0 }),
            json!({ "type": "debug", "id": 1, "open": gold }),
            json!({ "type": "debug", "id": 2, "set": gold, "as": "automatic", "value": "0" }),
            line("ask"),
            json!({ "type": "debug", "id": 3, "open": "root" }),
            line("Viv"),
            json!({ "type": "debug", "id": 4, "edit": gold }),
        ];
        let input: String = messages.iter().map(|m| format!("{m}\n")).collect();
        let output = Written::default();
        let mut vm = Vm::default();
        vm.compile_text(STORY, "test.cas").unwrap();
        calmadventure::glk::play(whole(vm.world), 1, std::io::Cursor::new(input), output.clone()).unwrap();
        let said: Vec<Value> = serde_json::Deserializer::from_slice(&output.0.take()).into_iter().map(|m| m.unwrap()).collect();
        let kinds: Vec<(&str, i64)> = said.iter().map(|m| (m["type"].as_str().unwrap(), m["id"].as_i64().or(m["gen"].as_i64()).unwrap())).collect();
        assert_eq!(kinds, [("update", 1), ("debug", 1), ("debug", 2), ("update", 2), ("update", 3), ("debug", 3), ("update", 4), ("debug", 4)]);
        assert_eq!(said[1]["nodes"], json!([]));
        assert_eq!(said[2]["text"], "gold, number, 0");
        assert_eq!(said[3]["content"][1]["text"][0]["content"][0]["text"], "You're broke.");
        assert_eq!(said[5]["error"], "The game is in the middle of a turn. Answer it first.");
        assert_eq!(said[7]["text"], "0");
    });
}
