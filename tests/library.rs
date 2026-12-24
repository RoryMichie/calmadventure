//! The image of the library, which has to come to the same as its source
//! whatever a story does. `examples/collide.rs` tries many more.

mod either;

use calmadventure::library::{kept, WHOLE};
use calmadventure::with_stack;
use either::{compile, difference};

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
    changes(&["match at primary: holder's contents = 5", "match at call: perform what by player on nothing and nothing = 5"]);
    // These make the library ambiguous, and so are found in its own files
    assert_eq!(same(&["match at call: location of (x) = x", "match at primary: player = 5"]), 2);
}

#[test]
fn definitions_can_be_replaced() {
    assert_eq!(same(&["replace def no answer = 5", "replace match say (text) = @print(text)"]), 0);
}

#[test]
fn a_library_begun_late_is_read_from_source() {
    let den = "The den is a room\nplay begins here\n";
    let late = [
        format!("match in units: zilch = 0\nuse stdlib.cai\n{den}"),
        format!("// A comment is nothing\n\nUse StdLib.cai\n{den}"),
        format!("use stdlib.cai\nuse ministdlib.cai\nuse kernel.cai\n{den}"),
    ];
    same(&late.each_ref().map(String::as_str));
}

#[test]
fn mistakes_come_to_the_same() {
    let wrong = ["replace def no answer = @print(5) @print(6)", "match in root: #status = 5\nsay lmap", "#quite new is 5"];
    assert_eq!(same(&wrong), 3);
}
