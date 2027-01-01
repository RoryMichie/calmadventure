//! The image of the library, which has to come to the same as its source
//! whatever a story does. `examples/collide.rs` tries many more.

mod either;

use calmadventure::library::{kept, write_image, Made, WHOLE};
use calmadventure::source::{write_library, LIBRARY};
use calmadventure::with_stack;
use either::{compile, compile_in, difference};
use std::path::{Path, PathBuf};

/// Compile each both ways, and give how many had a mistake.
fn same(stories: &[&str]) -> usize {
    let stories: Vec<String> = stories.iter().map(|s| s.to_string()).collect();
    with_stack(move || {
        let mut wrong = 0;
        for story in stories {
            let source = if story.contains("use ") { story } else { format!("use stdlib.cai\n{story}\nThe den is a room\nplay begins here\n") };
            let (from_image, from_source) = (compile(&source, false), compile(&source, true));
            if let Some(what) = difference(&from_image, &from_source) {
                panic!("{source}\n{what}");
            }
            wrong += !from_source.errors.is_empty() as usize;
        }
        wrong
    })
}

/// These change what something in the library means, or would have.
fn changes(stories: &[&str]) {
    assert_eq!(same(stories), 0);
    let stories: Vec<String> = stories.iter().map(|s| s.to_string()).collect();
    with_stack(move || {
        let alone = compile("use stdlib.cai", false).nodes;
        for story in stories {
            let with = compile(&format!("use stdlib.cai\n{story}\nThe den is a room\nplay begins here\n"), false).nodes;
            assert!(alone.iter().zip(&with).any(|(a, b)| a != b), "nothing was changed by {story}");
        }
    });
}

#[test]
fn both_have_an_image() {
    for file in WHOLE {
        let (known, all) = kept(file).expect("an image");
        assert!(known > 500 && known + 50 > all, "{file} has only {known} of {all}");
    }
}

#[test]
fn games_come_to_the_same() {
    assert_eq!(same(&[include_str!("../games/bedroom.cas"), include_str!("../games/guess.cas")]), 0);
}

#[test]
fn bigger_games_come_to_the_same() {
    assert_eq!(same(&[include_str!("../games/blackjack.cas"), include_str!("../games/house.cas")]), 0);
}

#[test]
fn patterns_can_change_the_library() {
    changes(&["def at primary: holder's contents = [5]", "def at call: perform what by player on nothing and nothing = 5"]);
    // What this changes is used by something without the words of it
    assert_eq!(same(&["def at comparison: scope all-visible where (x) = x"]), 1);
    // These make the library ambiguous, and so are found in its own files
    assert_eq!(same(&["def at call: location of (x) = x", "def at primary: player = 5"]), 2);
}

#[test]
fn definitions_can_be_replaced() {
    assert_eq!(same(&["replace def no value = 5", "replace def say (text) = @print(text)"]), 0);
    // What one gives is part of how others are read
    assert_eq!(same(&["replace def first of (items) = 1 is 1", "replace def lowest of (items) = items"]), 0);
    // The kernel asks if a count is more than something, as no list is
    assert_eq!(same(&["replace def count of (items) = [1, 2]"]), 1);
    // and so is what gives what it does, further off
    let far = ["use stdlib.cai\nreplace def in tail: {(body: block)} = \"x\"", "use ministdlib.cai\nreplace def all instances of (class) = true"];
    assert_eq!(same(&far), 2);
}

#[test]
fn a_property_can_become_an_adjective() {
    assert_eq!(same(&["pronouns is an adjective"]), 1);
    assert_eq!(same(&["article is an adjective", "worth is a property\nworth is an adjective"]), 0);
}

#[test]
fn a_library_begun_late_is_read_from_source() {
    let den = "The den is a room\nplay begins here\n";
    let late = [
        format!("def in units: zilch = 0\nuse stdlib.cai\n{den}"),
        format!("// A comment is nothing\n\nUse StdLib.cai\n{den}"),
        format!("use stdlib.cai\nuse ministdlib.cai\nuse kernel.cai\n{den}"),
    ];
    same(&late.each_ref().map(String::as_str));
}

/// A new folder for a test to have its own library in.
fn folder(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::remove_dir_all(&folder).ok();
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

/// What a story in a folder says, which has to be the same from source.
fn told(folder: &Path, source: &str) -> String {
    let (folder, source) = (folder.to_path_buf(), format!("{source}\nThe den is a room\nplay begins here\n"));
    with_stack(move || {
        let from_image = compile_in(folder.clone(), &source, false);
        assert_eq!(difference(&from_image, &compile_in(folder, &source, true)), None);
        if from_image.errors.is_empty() { from_image.said().to_string() } else { from_image.errors.join("\n") }
    })
}

/// Make the image of a library in a folder.
fn make(folder: &Path, library: &str) -> Result<Made, String> {
    let library = folder.join(library);
    with_stack(move || write_image(&library))
}

const MINE: &str = "use stdlib.cai\nuse more.cai\ndef shout (x) = \"[x]! // Loud\"\nsay \"Mine.\"\ngold is 2\n";
const STORY: &str = "use mine.cai\nsay \"[shout gold]\"\ngold is 3\nchips is gold + 1\nsay \"[chips] [extra]\"";

#[test]
fn a_library_can_have_an_image_beside_it() {
    let folder = folder("beside");
    std::fs::write(folder.join("mine.cai"), MINE).unwrap();
    std::fs::write(folder.join("more.cai"), "def extra = \"one\"\n").unwrap();
    let image = folder.join("mine.image");
    assert_eq!(make(&folder, "mine.cai"), Ok(Made::Written(image.clone())));
    let first = std::fs::read(&image).unwrap();
    assert_eq!(told(&folder, STORY), "Mine.\n2! // Loud\n4 one\n");
    assert!(std::fs::read(&image).unwrap() == first);

    // It is made again when any part of it changes
    std::fs::write(folder.join("more.cai"), "def extra = \"two\"\n").unwrap();
    assert_eq!(told(&folder, STORY), "Mine.\n2! // Loud\n4 two\n");
    let second = std::fs::read(&image).unwrap();
    assert!(second != first);
    // or when there is a file that it would have used
    std::fs::write(folder.join("numbers.cai"), format!("{}\ndef extra number = 5\n", library("numbers.cai"))).unwrap();
    assert_eq!(told(&folder, &format!("{STORY}\nsay extra number")), "Mine.\n2! // Loud\n4 two\n5\n");
    assert!(std::fs::read(&image).unwrap() != second);

    // One that is cut short does no harm
    let whole = std::fs::read(&image).unwrap();
    std::fs::write(&image, &whole[..whole.len() / 2]).unwrap();
    assert_eq!(told(&folder, STORY), "Mine.\n2! // Loud\n4 two\n");
    assert!(std::fs::read(&image).unwrap() == whole);

    // Mistakes are found as they would be without it
    std::fs::write(folder.join("more.cai"), "def extra = lmap\n").unwrap();
    assert!(told(&folder, STORY).contains("more.cai:1:"));
    assert!(make(&folder, "mine.cai").unwrap_err().contains("more.cai:1:"));
}

fn library(name: &str) -> &'static str {
    LIBRARY.iter().find(|(file, _)| *file == name).unwrap().1
}

#[test]
fn the_whole_library_can_be_changed() {
    let folder = folder("whole");
    write_library(&folder).unwrap();
    std::fs::write(folder.join("kernel.cai"), format!("{}\ndef my own = \"Mine\"\n", library("kernel.cai"))).unwrap();
    make(&folder, "stdlib.cai").unwrap();
    assert_eq!(told(&folder, "use stdlib.cai\nsay my own"), "Mine\n");
}

/// When a file was written, to know if it is again.
fn written(path: &Path) -> std::time::SystemTime {
    std::fs::metadata(path).unwrap().modified().unwrap()
}

#[test]
fn an_image_is_only_made_again_for_a_change() {
    let folder = folder("again");
    std::fs::write(folder.join("mine.cai"), "use stdlib.cai\nsay \"Mine.\"\n").unwrap();
    let image = folder.join("mine.image");
    assert_eq!(make(&folder, "mine.cai"), Ok(Made::Written(image.clone())));
    let first = written(&image);
    assert_eq!(make(&folder, "mine.cai"), Ok(Made::Current(image.clone())));
    // How its lines end is no change
    std::fs::write(folder.join("mine.cai"), "use stdlib.cai\r\nsay \"Mine.\"\r\n").unwrap();
    assert_eq!(told(&folder, "use mine.cai"), "Mine.\n");
    assert_eq!(make(&folder, "mine.cai"), Ok(Made::Current(image.clone())));
    assert_eq!(written(&image), first);
    std::fs::write(folder.join("mine.cai"), "use stdlib.cai\nsay \"Yours.\"\n").unwrap();
    assert_eq!(make(&folder, "mine.cai"), Ok(Made::Written(image)));
    assert_eq!(told(&folder, "use mine.cai"), "Yours.\n");
}

#[test]
fn an_unchanged_copy_of_the_library_needs_no_image() {
    let folder = folder("copy");
    write_library(&folder.join("lib")).unwrap();
    let taken = |folder: &Path, file: &str| {
        let (folder, source) = (folder.to_path_buf(), format!("use {file}\n"));
        with_stack(move || {
            let mut vm = calmadventure::vm::Vm::default();
            vm.dir = folder;
            vm.compile_text(&source, "test.cas").unwrap();
            vm.world.library.is_some()
        })
    };
    let lib = folder.join("lib");
    for file in WHOLE {
        assert_eq!(make(&lib, file), Ok(Made::Included));
        assert!(taken(&lib, file) && taken(&folder, &format!("lib/{file}")));
    }
    assert!(!lib.join("stdlib.image").exists());
    assert_eq!(told(&folder, "use lib/stdlib.cai\nsay \"Hi.\""), "Hi.\n");
    std::fs::write(lib.join("kernel.cai"), format!("{}\ndef my own = \"Mine\"\n", library("kernel.cai"))).unwrap();
    assert!(!taken(&lib, "stdlib.cai") && !taken(&folder, "lib/stdlib.cai"));
    assert_eq!(make(&lib, "stdlib.cai"), Ok(Made::Written(lib.join("stdlib.image"))));
    assert!(taken(&lib, "stdlib.cai"));
}

#[test]
fn nothing_else_is_written_over() {
    let folder = folder("else");
    std::fs::write(folder.join("mine.cai"), MINE.replace("use more.cai\n", "")).unwrap();
    std::fs::write(folder.join("mine.image"), "a picture").unwrap();
    assert!(make(&folder, "mine.cai").unwrap_err().contains("something else"));
    assert_eq!(told(&folder, "use mine.cai"), "Mine.\n");
    assert_eq!(std::fs::read(folder.join("mine.image")).unwrap(), b"a picture");
    assert!(make(&folder, "none.cai").is_err());
}

#[test]
fn mistakes_come_to_the_same() {
    let wrong = ["replace def no value = @print(5) @print(6)", "def in root: #status = 5\nsay lmap", "#quite new is 5"];
    assert_eq!(same(&wrong), 3);
}
