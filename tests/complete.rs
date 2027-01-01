//! What an editor is told could be written at a place.

use calmadventure::complete::{Asked, Completer, Item, Unsaved};
use calmadventure::vm::Vm;
use calmadventure::with_stack;
use calmadventure::world::Entity;

const HOUSE: &str = include_str!("../games/house.cas");

fn files(completer: &mut Completer, files: &[(&str, &str)], current: usize, explain: bool) -> Vec<Item> {
    let at = files[current].1.find('|').expect("a place");
    let files: Vec<Unsaved> = files.iter().map(|(name, text)| Unsaved { name: name.to_string(), path: None, text: text.replacen('|', "", 1) }).collect();
    let at = files[current].text[..at].encode_utf16().count();
    completer.complete(&Asked { files, folder: None, current, at, explain })
}

/// What is offered at the | of a line at the end of a story.
fn after(story: &str, line: &str) -> Vec<Item> {
    let (story, line) = (story.to_string(), line.to_string());
    with_stack(move || files(&mut Completer::default(), &[("a.cas", &format!("{story}\n{line}\n"))], 0, false))
}

/// What is said of the | of a line.
fn told(story: &str, line: &str) -> Option<(String, String)> {
    let (story, line) = (story.to_string(), line.to_string());
    with_stack(move || files(&mut Completer::default(), &[("a.cas", &format!("{story}\n{line}\n"))], 0, true)).pop().map(|item| (item.name, item.about))
}

fn named<'a>(items: &'a [Item], name: &str) -> &'a Item {
    items.iter().find(|item| item.name == name).unwrap_or_else(|| panic!("no {name} in {:?}", items.iter().map(|i| &i.name).collect::<Vec<_>>()))
}

fn first(items: &[Item], count: usize) -> Vec<&str> {
    items.iter().take(count).map(|item| item.name.as_str()).collect()
}

/// The library offers all that it and a story declare, whatever way that is
/// done. A new way needs a pattern in `autocomplete`.
#[test]
fn every_name_is_offered() {
    for story in [HOUSE, include_str!("../games/blackjack.cas"), include_str!("../games/bedroom.cas"), "use ministdlib.cai\nname and worth are properties\nfriends relates many people to many people, undirected\nowner relates many items to one person, with inverse belongings\nusing relates many people to many items\nto use and to be using mean using"] {
        let items = after(story, "|");
        let names = with_stack(move || {
            let mut vm = Vm::default();
            vm.compile_text(story, "a.cas").unwrap_or_else(|e| panic!("{}", e.join("\n")));
            vm.world.names.iter().filter(|(_, entity)| !matches!(entity, Entity::Object(id) if vm.world.objects[*id as usize].name.is_empty())).map(|(name, _)| name.clone()).collect::<Vec<_>>()
        });
        // This one only ever stands for a thing while rules are made
        let missing: Vec<_> = names.iter().filter(|name| **name != "end of a link" && !items.iter().any(|item| item.name.to_lowercase() == **name)).collect();
        assert!(missing.is_empty(), "not offered: {missing:?}");
    }
}

#[test]
fn what_fits_comes_first() {
    let all = after(HOUSE, "the lamp is |");
    assert_eq!(all[0].name, "lit");
    assert_eq!(all[0].about, "adjective");
    assert_eq!(named(&all, "openable").about, "adjective, in world.cai");

    let all = after(HOUSE, "the lamp's |");
    assert_eq!(first(&all, 1), ["dial"]);
    assert!(named(&all, "location").fits && !named(&all, "desk").fits && !named(&all, "lit").name.is_empty());

    // By what it is about to be
    let all = after(HOUSE, "The pen is a |");
    assert!(all.iter().take(8).all(|item| item.about.contains("class")), "{:?}", first(&all, 8));
    assert!(!all.iter().any(|item| item.name == "pen"), "it isn't there yet");

    let all = after(HOUSE, "move the |");
    assert_eq!(first(&all, 3), ["brass key", "cellar", "desk"]);
    assert_eq!(named(&all, "lamp").about, "item in the study");
    assert_eq!(first(&after(HOUSE, "move lamp |"), 1), ["to"]);

    assert_eq!(first(&after(HOUSE, "when |"), 1), ["lighting"]);
    let all = after(HOUSE, "when trying to |");
    for verb in ["light", "take", "give", "drop", "put"] {
        assert!(named(&all, verb).fits, "{verb}");
    }
    assert!(named(&after(HOUSE, "say \"It is [the |"), "lamp").fits);
}

#[test]
fn a_statement_can_begin_in_a_block() {
    for line in ["when every turn {\n  let secret be 5\n  |\n}", "when every turn {\n  let secret be 5\n  say s|\n}", "def twice (secret) = s|", "def twice (secret) {\n  s|"] {
        let all = after(HOUSE, line);
        assert_eq!((all[0].name.as_str(), all[0].about.as_str(), all[0].fits), ("secret", "local", true), "{line}");
        assert_eq!(named(&all, "play sound").fits, !line.contains("say"), "{line}");
    }
    assert!(named(&after(HOUSE, "if lamp is lit, |"), "say").score > 50);
}

#[test]
fn a_name_goes_on_from_its_first_words() {
    let all = after(HOUSE, "move the iron k|");
    assert_eq!((all[0].name.as_str(), all[0].back, all[0].fits), ("iron key", 5, true));
    // So does a pattern, from as many of its words as are there
    let all = after(HOUSE, "play |");
    assert_eq!((named(&all, "play sound").back, named(&all, "play sound").fits), (5, true));
    assert!(!after(HOUSE, "the |").iter().any(|item| item.back > 0), "an article begins nothing");
    assert_eq!(told(HOUSE, "play so|und \"a\"").unwrap().0, "play sound");
    assert_eq!(named(&after(HOUSE, "story |"), "story author").back, 6);
    // Only from the start of a word
    assert_eq!(named(&after(HOUSE, "move the environ k|"), "iron key").back, 0);
}

/// A statement that isn't finished takes nothing away from what is after it,
/// and nor does a mistake.
#[test]
fn the_rest_is_still_known() {
    let story = HOUSE.replace("The desk is a", "say \"[the |\nwobble wobble\nThe desk is a");
    let all = with_stack(move || files(&mut Completer::default(), &[("a.cas", &story)], 0, false));
    assert!(named(&all, "desk").fits && named(&all, "lamp").fits && named(&all, "study").fits);
}

#[test]
fn a_file_that_is_not_saved_is_read_from_the_editor() {
    with_stack(|| {
        let mut completer = Completer::default();
        let main = "use stdlib.cai\nuse maze.cai\nThe den is a room\n";
        let maze = "// Twisty,\n// and little.\n//\n// All alike.\nThe maze is a room\nmove the |\n";
        let all = files(&mut completer, &[("a.cas", main), ("maze.cai", maze)], 1, false);
        assert_eq!(named(&all, "den").about, "room, in a.cas");
        assert_eq!((named(&all, "maze").about.as_str(), named(&all, "maze").comment.as_deref()), ("room", Some("Twisty, and little.\nAll alike.")));
        // What is kept from before is not for a story that has changed
        let all = files(&mut completer, &[("a.cas", &main.replace("den", "lair")), ("maze.cai", maze)], 1, false);
        assert!(all.iter().any(|item| item.name == "lair") && !all.iter().any(|item| item.name == "den"));
    });
}

/// A story's own patterns, and what their code is told.
/// Even if what is saved has an image, which hasn't what the editor has.
#[test]
fn an_image_is_not_used_for_what_is_not_saved() {
    let folder = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("unsaved");
    std::fs::create_dir_all(&folder).unwrap();
    let (library, image) = (folder.join("mine.cai"), folder.join("mine.image"));
    std::fs::remove_file(&image).ok();
    std::fs::write(&library, "use stdlib.cai\nthe attic is a room\n").unwrap();
    let path = library.clone();
    with_stack(move || calmadventure::library::write_image(&path)).unwrap();
    let before = std::fs::read(&image).unwrap();
    let story = "use mine.cai\nthe hall is a room\n";
    for (text, has_cellar) in [("use stdlib.cai\r\nthe attic is a room\r\n", false), ("use stdlib.cai\nthe cellar is a room\n", true)] {
        let files = vec![
            Unsaved { name: "a.cas".into(), path: None, text: story.into() },
            Unsaved { name: "mine.cai".into(), path: Some(library.clone()), text: text.into() },
        ];
        let asked = Asked { files, folder: Some(folder.clone()), current: 0, at: story.len(), explain: false };
        let items = with_stack(move || Completer::default().complete(&asked));
        assert_eq!(items.iter().any(|item| item.name == "cellar"), has_cellar);
        assert_eq!(items.iter().any(|item| item.name == "attic"), !has_cellar);
    }
    assert!(std::fs::read(&image).unwrap() == before);
}

#[test]
fn a_story_can_offer_names_of_its_own() {
    let story = "use ministdlib.cai\n\
        def in autocomplete: spell (name: word) costs (n: digits) = @autocomplete-offer(name, {@list(if @ends-with(@typed-line(), \"cast\") {100} else {0}, \"a spell for [n], after [@typed-line()]\")})\n\
        def in autocomplete: hero (name: word) = @autocomplete-offer(name)\n\
        def in autocomplete: odd (name: word) = @autocomplete-offer(name, {@panic(\"no\")})\n\
        def spell (name: word) costs (n: digits) = nothing\n\
        def hero (name: word) = nothing\n\
        def odd (name: word) = nothing\n\
        def cast (what) = nothing\n\
        spell frotz costs 5\nhero gnusto\nodd xyzzy";
    let all = after(story, "cast |");
    assert_eq!((named(&all, "frotz").about.as_str(), named(&all, "frotz").score), ("a spell for 5, after cast", 100));
    assert_eq!(named(&all, "gnusto").about, "name");
    assert_eq!(named(&all, "xyzzy").about, "name");
    assert!(!after(story, "say |").iter().any(|item| item.name == "frotz"), "nothing at all is never to be offered");
}

#[test]
fn what_is_there_can_be_asked_about() {
    let is = |line: &str, name: &str, about: &str| assert_eq!(told(HOUSE, line), Some((name.into(), about.into())), "{line}");
    is("move the la|mp to desk", "lamp", "item in the study");
    is("move the iron k|ey to desk", "iron key", "door-key in the hallway");
    is("move the i|ron key to desk", "iron key", "door-key in the hallway");
    is("when taki|ng the lamp, say 1", "taking", "action of person, in verbs.cai");
    is("def twice (number) = num|ber + number", "number", "local");
    is("say \"[the la|mp]\"", "lamp", "item in the study");
    is("move| the lamp to desk", "move", "move (object) to (holder), in world.cai");
    assert_eq!(told(HOUSE, "move the wob|ble to desk"), None);
}

#[test]
fn a_story_with_no_library_has_only_its_own() {
    let all = after("def greet (who) = @print-line(who)\ndef the world = \"world\"", "greet the |");
    assert_eq!(first(&all, 1), ["world"]);
    assert_eq!(first(&after("", "|"), 9), ["use"]);
}
