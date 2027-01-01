//! The language and the VM, through small stories.

use calmadventure::file::{read_world, write_save, write_world};
use calmadventure::pack::{pack, whole};
use calmadventure::play::Game;
use calmadventure::vm::Vm;
use calmadventure::with_stack;
use calmadventure::world::World;

/// A world can't leave its thread, so this is only called inside
/// `with_stack`.
fn compile(source: &str) -> Result<(World, String), String> {
    let mut vm = Vm::default();
    vm.compile_text(&format!("use stdlib.cai\n{source}"), "test.cas").map_err(|e| e.join("\n"))?;
    let out = vm.take_output();
    Ok((from_file(vm.world), out))
}

/// A story as it is once it has been to a file and back, without what play
/// can't reach.
fn from_file(world: World) -> World {
    read_world(&write_world(&pack(world, false)).unwrap()).unwrap()
}

/// What a story says while it is being compiled.
fn says(source: &str) -> String {
    let source = source.to_string();
    with_stack(move || compile(&source).unwrap_or_else(|e| panic!("{e}")).1)
}

fn error(source: &str) -> String {
    let source = source.to_string();
    with_stack(move || match compile(&source) {
        Ok((_, out)) => panic!("this compiled, and said {out:?}"),
        Err(message) => message,
    })
}

const ROOM: &str = "The den is a room\nplay begins here\n";

/// Play a story in one room, giving what each line is answered with. It is
/// played as a file, and also as it was compiled, which has to go the same
/// way: packing a story puts library code where it is used, and mustn't
/// change what any of it does.
fn play(source: &str, seed: u64, lines: &[&str]) -> Vec<String> {
    let source = format!("use stdlib.cai\n{ROOM}{source}");
    let lines: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    with_stack(move || {
        let mut vm = Vm::default();
        vm.compile_text(&source, "test.cas").unwrap_or_else(|e| panic!("{}", e.join("\n")));
        let played = |world: World| -> Vec<String> {
            let (mut game, _) = Game::start(world, seed, "unused.sav".into());
            lines.iter().map(|line| game.turn(line).trim_end().to_string()).collect()
        };
        let to_debug = played(read_world(&write_save(&whole(vm.world.clone())).unwrap()).unwrap());
        let (plain, packed) = (played(vm.world.clone()), played(from_file(vm.world)));
        assert_eq!(plain, to_debug, "it was changed by being made to debug");
        // Where a mistake was is told by what was called to get there
        let without_calls = |said: &String| said.lines().filter(|l| !l.starts_with("  in ")).map(|l| l.trim_end_matches(']').to_string()).collect::<Vec<_>>();
        for (plain, packed) in plain.iter().zip(&packed) {
            assert_eq!(without_calls(plain), without_calls(packed), "it was changed by being packed");
        }
        packed
    })
}

const THINGS: &str = "The table is a supporter in the den\nthe table is fixed\nThe brass lamp is an item in the table\nThe red coin is an item in the den\nThe blue coin is an item in the den\nThe box is a container in the den\nThe pearl is an item in the box\nThe rug is an item in the den\nthe rug is scenery\nBob is a person in the den\n";

#[test]
fn a_scope_and_a_group_cant_share_a_name() {
    for name in ["description", "number", "chosen", "command"] {
        assert!(error(&format!("def scope {name} = everything visible")).contains(&format!("\"{name}\" is already a group")));
    }
    assert!(error("def scope tasty = everything visible\ndef in tasty: very").contains("\"tasty\" is already a scope"));
}

#[test]
fn a_scope_can_be_wanted_while_it_is_read() {
    let first = "def first (x: tasty) = x\nwhen typing \"nibble [x: tasty]\", say \"Yum, [x].\"\nThe bun is an item in the den\n";
    let tasty = "def scope tasty = everything within the den where it is the bun";
    assert_eq!(play(&format!("{first}{tasty}"), 1, &["nibble bun"]), ["Yum, bun."]);
    // It would have to be known to know it
    assert!(error(&format!("The den is a room\nplay begins here\n{first}def scope tasty = first bun")).contains("I can't read this"));
}

#[test]
fn a_pattern_can_use_itself() {
    let down = "def down from (n) = if n < 1, 0 else down from (n - 1)\ndef ping (x) = pong x\ndef pong (x) = ping x\n";
    let answers = play(&format!("{down}when typing \"count\", say down from 5\nwhen typing \"serve\", say ping 5"), 1, &["count", "serve"]);
    assert_eq!(answers[0], "0");
    assert!(answers[1].contains("too deep"), "{}", answers[1]);
}

#[test]
fn a_routines_name_can_end_in_when() {
    assert_eq!(says("def ask when = \"Now.\"\nsay ask when"), "Now.\n");
}

#[test]
fn all_is_done_one_at_a_time() {
    let all = |lines: &[&str]| play(THINGS, 1, lines);
    // Not what is fixed, or scenery, or alive, or will come with the box
    assert_eq!(all(&["take all"]), ["Brass lamp: Taken.\nRed coin: Taken.\nBlue coin: Taken.\nBox: Taken."]);
    let said = all(&["take all", "take all", "put all in box", "drop everything", "drop all", "undo", "i"]);
    assert_eq!(said[1], "There is nothing to do that with.");
    assert!(said[2].contains("Blue coin: You put the blue coin into the box.") && !said[2].contains("Box:"), "{}", said[2]);
    assert_eq!(said[3..5], ["Box: Dropped.", "There is nothing to do that with."]);
    assert!(said[6].contains("box"), "{}", said[6]);
}

#[test]
fn several_things_can_be_named() {
    let all = |lines: &[&str]| play(THINGS, 1, lines);
    assert_eq!(all(&["take the lamp, box and red coin"]), ["Brass lamp: Taken.\nBox: Taken.\nRed coin: Taken."]);
    assert_eq!(all(&["take lamp and lamp and rug"]), ["Brass lamp: Taken.\nRug: That's fixed in place."]);
    assert_eq!(all(&["take all but the lamp and coin"]), ["Box: Taken."]);
    assert_eq!(all(&["take all except for box, lamp, and red coin"]), ["Blue coin: Taken."]);
    // One on its own is as it always was
    assert_eq!(all(&["take lamp"]), ["Taken."]);
    assert_eq!(all(&["take lamp and coin", "red"]), ["Which do you mean, the red coin or the blue coin?", "Brass lamp: Taken.\nRed coin: Taken."]);
    assert_eq!(all(&["take lamp and moon", "take all but moon"]), ["You can't see any such thing, unless you already have it."; 2]);
    assert_eq!(all(&["examine all"]), ["You can only do that with one thing at a time."]);
}

#[test]
fn things_can_be_taken_from_others() {
    let source = format!("{THINGS}The gold coin is an item in the box\nThe bag is a container in the den\nThe ruby is an item in the bag\nThe chest is a container in the den\nthe chest is openable\nThe wig is an item in the chest\nThe slot is an item in the box\nthe slot is fixed\n");
    let all = |lines: &[&str]| play(&source, 1, lines);
    // All is only what is in there, and can be taken
    assert_eq!(all(&["take all from box", "take all from box"]), ["Pearl: Taken.\nGold coin: Taken.", "There is nothing to take from the box."]);
    // What it is from can say why there is nothing, whatever it is
    assert_eq!(all(&["take all from chest", "take everything from bob", "take all off rug", "take all from me"]), ["The chest is closed.", "There is nothing to take from Bob.", "There is nothing to take from the rug.", "There is nothing to take from you."]);
    assert_eq!(all(&["take lamp from bob", "take all from moon"]), ["Bob doesn't have the brass lamp.", "You can't see any such thing."]);
    let guarded = format!("{source}when trying to take from Bob, refuse \"Bob glares.\"\nwhen typing \"rob\", player.take from Bob\n");
    assert_eq!(play(&guarded, 1, &["take all from bob", "take lamp from bob", "rob", "take lamp"]), ["Bob glares.", "Bob glares.", "Bob glares.", "Taken."]);
    assert_eq!(all(&["get all but pearl from the box", "remove lamp off table"]), ["Gold coin: Taken.", "Taken."]);
    // The coin that is in the box is the one meant
    assert_eq!(all(&["take coin from box"]), ["Taken."]);
    assert_eq!(all(&["take pearl and coin from box"]), ["Pearl: Taken.\nGold coin: Taken."]);
    // From something being carried
    assert_eq!(all(&["take box", "take all from box"])[1], "Pearl: Taken.\nGold coin: Taken.");
    // What isn't there is refused, but not what is named with it
    assert_eq!(all(&["take ruby from box", "take pearl and ruby from box"]), ["The ruby isn't in the box.", "Pearl: Taken.\nRuby: The ruby isn't in the box."]);
    assert_eq!(all(&["take pearl from table", "take lamp from chest", "take slot from box"]), ["The pearl isn't on the table.", "The chest is closed.", "That's fixed in place."]);
    // And something inside something else in there is still in there
    assert_eq!(all(&["put bag in box", "take bag", "put bag in box", "take ruby from box"])[3], "Taken.");
    assert_eq!(all(&["take moon from box", "take moon"]), ["You can't see any such thing, unless you already have it."; 2]);
    // Rules can be about both
    let rule = format!("{source}when taking the pearl from the box, say \"Pop!\" instead\nwhen typing \"order\", Bob.take ruby from bag\n");
    assert_eq!(play(&rule, 1, &["take pearl from box", "order"]), ["Pop!", "Bob takes the ruby."]);
}

#[test]
fn a_dot_reads_a_property_unless_it_is_an_action() {
    let source = "weight is a property\nshiny and glowing are adjectives\nThe lamp is an item in the den\nthe lamp's weight is 5\nthe lamp is shiny\nthe lamp's location's description is \"Dim.\"\nchore is a property\nthe lamp's chore is {say \"Swept.\"}\n\
        when typing \"weigh\" {\n  lamp.weight is lamp.weight + 1\n  lamp.weight += 1\n  say \"[lamp.weight] [the lamp's weight]\"\n}\nwhen typing \"where\", say lamp.location.description\nwhen typing \"chore\", lamp.chore\n\
        when typing \"ask\", if lamp.shiny and not lamp.glowing, say \"Shiny.\"\n\
        // An action even though it is declared after\nwhen typing \"polish\", player.polish\npolish is an adjective\npolishing is an action of person\nwhen polishing, say \"Rub rub.\"";
    assert_eq!(play(source, 1, &["weigh", "where", "chore", "ask", "polish"]), ["7 7", "Dim.", "Swept.", "Shiny.", "Rub rub."]);
}

#[test]
fn several_things_can_be_given() {
    let source = format!("{THINGS}when giving something to Bob, move noun to Bob instead\nwhen someone has given, say \"Thanks.\"\n");
    let said = play(&source, 1, &["take lamp and box", "give all to bob", "i", "take red coin and blue coin", "give red coin and blue coin to me"]);
    assert_eq!(said[1..3], ["Box: Thanks.\nBrass lamp: Thanks.", "You are carrying nothing."]);
    assert!(said[4].starts_with("Red coin: ") && said[4].contains("\nBlue coin: "), "{}", said[4]);
}

#[test]
fn a_guard_is_tried_on_each_of_several() {
    let source = format!("{THINGS}the red coin is edible\nthe pearl is edible\ndef in command: munch (x: each visible) provided x is edible = say \"Yum.\"\ndef in command: munch (x: each visible) = say \"No.\"\n");
    let said = play(&source, 1, &["munch all", "munch all but pearl", "munch coin", "munch coin and pearl", "munch pearl and lamp"]);
    assert_eq!(said, ["Red coin: Yum.\nPearl: Yum.", "Red coin: Yum.", "Yum.", "Red coin: Yum.\nPearl: Yum.", "Pearl: No.\nBrass lamp: No."]);
}

#[test]
fn a_storys_own_commands_can_take_several() {
    let source = "salt and pepper is an item in the den\nrubbing is an action of person\nwhen rubbing the brass lamp, say \"It hums.\"\nwhen rubbing the box {\n  player.win\n}\n\
        when typing \"rub [x: each visible]\", player.rub x\ndef scope tasty = [the rug, the box]\nwhen typing \"lick [x: each tasty]\", say \"Yum.\"\nwhen typing \"turn\", say turns";
    let said = play(&format!("{THINGS}{source}"), 1, &["take salt and pepper", "drop salt and pepper", "lick all", "turn", "rub coin and box", "lick all but rug", "rub lamp and red coin", "rub all but coin"]);
    assert_eq!(said[0], "Taken.");
    // It is one turn, however many there are
    assert_eq!(said[2..4], ["Rug: Yum.\nBox: Yum.", "4"]);
    assert_eq!(said[5..7], ["Box: Yum.", "Brass lamp: It hums.\nRed coin:"]);
    // Nothing more is done once it is over
    assert!(!said[7].contains("lamp") && said[7].ends_with("Box: *** You have won ***"), "{}", said[7]);
    assert!(error("when typing \"tie [x: each held] to [y: each held]\", say x").contains("only one hole can say each"));
}

#[test]
fn every_way_to_write_a_pattern_can_do_the_same() {
    // The same command three ways
    let ways = [
        "when typing \"lick/taste [x: each visible]\", say \"Yum.\"",
        "def in command: lick/taste (x: each visible) = say \"Yum.\"",
        "def add \"(pattern: raw except \")\" to (group: word) (body: tail using pattern) = @define(group, pattern, body)\nadd \"lick/taste [x: each visible]\" to command, say \"Yum.\"",
    ];
    for source in ways {
        let said = play(&format!("{THINGS}{source}"), 1, &["lick rug", "taste rug and box"]);
        assert_eq!(said, ["Yum.", "Rug: Yum.\nBox: Yum."], "{source}");
    }
    assert_eq!(says("def in size: big/large = 2\ndef in size: and\\/or = 3\ndef size (n: size) = n\nsay size big\nsay size large\nsay size and/or"), "2\n2\n3\n");
    assert!(error("def in size: and\\/or = 3\ndef size (n: size) = n\nsay size or").contains("can't read this"));
}

#[test]
fn a_fact_that_begins_with_a_word_can_be_denied() {
    let kettle = "heat is 20\ndef the kettle is hot = @fact(heat > 90, heat is 100, heat is 20)\n";
    assert_eq!(
        says(&format!("{kettle}if the kettle is not hot, say 1\nthe kettle is hot\nif the kettle is not hot, say 2\nsay heat\nthe kettle is not hot\nsay heat\nif not the kettle is hot and heat is 20, say 3")),
        "1\n100\n20\n3\n"
    );
    // With a hole further on, and one where the first verb is its own
    let source = "gold is 5\ndef the price of (x) is fair = x < gold\ndef the odds are good = gold is 5\n";
    assert_eq!(says(&format!("{source}if the price of 9 is not fair, say 1\nif the price of 2 is not fair, say 2\nif the odds are not good, say 3\ngold is 1\nif the odds are not good, say 4")), "1\n4\n");
    // Only its own verb counts, and not one in what fills a hole
    assert_eq!(says("n is 5\ndef odd choice (x) = x\nif odd choice (n is 5) is not true, say 1\nif odd choice (n is not 5) is not true, say 2"), "2\n");
}

#[test]
fn a_fact_can_be_about_each_of_several() {
    let gems = "The den is a room\nThe attic is a room\nlit is an adjective\nweight is a property\ngem is a subclass of entity\nThe ruby is a gem in the den\nThe opal is a gem in the den\nThe pearl is a gem in the attic\nruby is lit\nruby's weight is 5\nflag is a bool\n";
    let so = |tests: &[&str]| {
        let lines: String = tests.iter().map(|test| format!("if {test} {{say 1}} else {{say 0}}\n")).collect();
        says(&format!("{gems}{lines}")).replace('\n', "")
    };
    assert_eq!(so(&["every gem is lit", "each gem is not lit", "all gems are lit", "all gems are not lit", "no gem is lit", "no gems are lit"]), "000000");
    assert_eq!(so(&["every gem in the attic is lit", "every gem in the attic is not lit", "every lit gem is in the den", "every gem that is lit is in the attic"]), "0110");
    assert_eq!(so(&["every gem whose weight is 5 is lit", "all gems in the den are in the den", "all lit gems are in the attic", "not every gem is lit"]), "1101");
    // If there are none, it is true of every one of them
    assert_eq!(so(&["every gem whose weight is 9 is lit", "no gem whose weight is 9 is lit"]), "11");
    assert_eq!(so(&["there is a lit gem", "there is not a lit gem", "there is a lit gem in the attic", "there is no lit gem in the attic", "there are no lit gems"]), "10010");
    // Named ones, which have to be with "are"
    assert_eq!(so(&["the ruby and the opal are lit", "opal and ruby are lit", "ruby and opal are not lit", "ruby and opal and pearl are in the den", "ruby and opal are in the den"]), "00001");
    assert_eq!(so(&["flag is false and ruby and opal are in the den", "flag and ruby is lit", "ruby is lit and opal is lit"]), "100");
    assert_eq!(so(&["ruby and opal and pearl are in the attic", "ruby and ruby and opal and opal are in the den", "ruby and ruby and ruby and opal are lit"]), "010");
    // However many there are
    assert_eq!(so(&["ruby and ruby and ruby and ruby and opal are lit", "ruby and ruby and ruby and ruby and ruby are lit", "opal and ruby and ruby and ruby and ruby and ruby are lit"]), "010");
    // Of a class, without an article
    assert_eq!(so(&["all gems are entities", "all gems are items", "all gems are not items", "ruby and opal are gems", "ruby and the den are gems", "ruby and opal are not rooms"]), "101101");
    // A list is still one
    assert_eq!(so(&["(all gems that are lit) is empty", "(count of all gems) is 3"]), "01");

    let after = |statement: &str, tests: &str| says(&format!("{gems}{statement}\nsay \"[all gems that are {tests}]\"")).trim_end().to_string();
    assert_eq!(after("every gem in the den is lit", "lit"), "Ruby and opal");
    assert_eq!(after("all gems are lit", "lit"), "Ruby, opal, and pearl");
    assert_eq!(after("all gems are not lit", "lit"), "Nothing");
    assert_eq!(after("every gem is not lit", "lit"), "Nothing");
    assert_eq!(after("the opal and the pearl are lit", "lit"), "Ruby, opal, and pearl");
    assert_eq!(after("ruby and opal are not lit", "lit"), "Nothing");
    assert_eq!(after("ruby and opal are in the attic", "in the attic"), "Ruby, opal, and pearl");
    assert!(error(&format!("{gems}no gem is lit")).contains("can be tested, but not made true"));
    assert!(error(&format!("{gems}there is a lit gem")).contains("can be tested, but not made true"));
    assert!(error(&format!("{gems}there is no lit gem")).contains("can be tested, but not made true"));

    // In rules, and for a thing that comes true
    let source = "lit is an adjective\ngem is a subclass of item\nThe ruby is a gem in the den\nThe opal is a gem in the den\n\
        when every gem becomes lit, say \"All.\"\nafter taking a gem and no gem is lit, say \"Dark.\"\nwhen typing \"rub [x: visible]\", x is lit\n";
    assert_eq!(play(source, 1, &["take ruby", "rub ruby", "rub opal"]), ["Taken.\nDark.", "", "All."]);
}

#[test]
fn it_is_what_the_last_command_was_about() {
    let source = "polished is an adjective\nThe bell is an item in the den\nThe rag is an item in the den\nThe tin is a container in the den\n\
        Ada is a person in the den\nAda's pronouns are she\nThe north door is an item in the den\n\
        when typing \"polish [x: visible]\", say \"([@name(x)])\"\nwhen typing \"dust [x: each visible]\", say \"dust\"\n\
        when typing \"rub [x: visible] on [y: visible]\", say \"([@name(x)] on [@name(y)])\"\n\
        def in shiny: bright (x: visible) = x\nwhen typing \"buff [x: shiny]\", say \"([@name(x)])\"\n\
        when typing \"point [way: directions]\", say \"There.\"\nwhen typing \"hum\", say \"Hm.\"\n";
    let last = |lines: &[&str]| play(source, 1, lines).pop().unwrap();
    // Whether it does an action or not
    assert_eq!(last(&["polish bell", "polish it"]), "(bell)");
    assert_eq!(last(&["take rag", "polish bell", "polish it"]), "(bell)");
    assert_eq!(last(&["polish bell", "take rag", "polish it"]), "(rag)");
    assert_eq!(last(&["polish bell", "take it", "drop it"]), "Dropped.");
    // The first of two, and "it" in a command is still what it was
    assert_eq!(last(&["rub rag on bell", "polish it"]), "(rag)");
    assert_eq!(last(&["polish bell", "rub rag on it"]), "(rag on bell)");
    assert_eq!(last(&["take rag", "polish tin", "put rag in it", "polish it"]), "(rag)");
    // The last of several, and one in a pattern of the story's own
    assert_eq!(last(&["dust bell and rag", "polish it"]), "(rag)");
    assert_eq!(last(&["buff bright bell", "polish it"]), "(bell)");
    // Not the player, a direction, or a command with nothing in it
    for between in ["polish me", "examine me", "point north", "hum", "polish moon"] {
        assert_eq!(last(&["polish bell", between, "polish it"]), "(bell)", "{between}");
    }
    assert_eq!(last(&["polish ada", "polish her"]), "(Ada)");
    // Undo takes that back too
    assert_eq!(last(&["polish bell", "polish rag", "undo", "polish it"]), "(bell)");
    assert_eq!(last(&["polish it"]), "You can't see any such thing.");
}

#[test]
fn an_object_is_not_a_condition() {
    let start = "The den is a room\nlit is an adjective\nThe ruby is an item in the den\nThe opal is an item in the den\nkeeper is a variable\n";
    for test in ["ruby", "the ruby or the opal is lit", "ruby and opal is lit", "not ruby", "opal is lit or ruby", "keeper"] {
        let message = error(&format!("{start}keeper is ruby\nif {test}, say 1"));
        assert!(message.contains("ruby is an object, which can't be true or false"), "{test}: {message}");
    }
    let message = error(&format!("{start}say [1, 2] where ruby"));
    assert!(message.contains("can't be true or false"), "{message}");
    // Nothing is still false, and "exists" is how to find out
    assert_eq!(says(&format!("{start}if keeper {{say 1}} else {{say 2}}\nif keeper exists {{say 1}} else {{say 2}}\nkeeper is ruby\nif keeper exists {{say 1}} else {{say 2}}")), "2\n2\n1\n");
}

#[test]
fn def_works_in_a_block() {
    // A command, and undoing that there is one. Its body can use what `let`
    // made, as any closure can
    let source = "when typing \"learn [x: visible]\" {\n  let n be 0\n  def in command: hum/sing (y: visible) {\n    n += 1\n    say \"[The x] hums to [the y]. [n]\"\n  }\n  say \"Learnt.\"\n}\n";
    let said = play(&format!("{THINGS}{source}"), 1, &["hum box", "learn rug", "hum box", "sing rug", "learn box", "hum rug", "undo", "undo", "hum box"]);
    assert_eq!([&said[2], &said[3], &said[5]], ["The rug hums to the box. 1", "The rug hums to the rug. 2", "The box hums to the rug. 1"], "{said:?}");
    let undone = play(&format!("{THINGS}{source}"), 1, &["hum box", "learn rug", "undo", "hum box"]);
    assert_eq!(undone[0], undone[3]);

    // Ordinary code, which everything already using it follows, even what
    // is in the library
    let source = "def mood = \"calm\"\nwhen typing \"look in\", say mood\nwhen typing \"rage\" {\n  def mood = \"cross\"\n  replace def complaint about (report) when reason of report is \"verb\" = \"Grr.\"\n}\n";
    let said = play(source, 1, &["look in", "rage", "look in", "xyzzy", "rage", "look in"]);
    assert_eq!([&said[0], &said[2], &said[3], &said[5]], ["calm", "cross", "Grr.", "cross"], "{said:?}");

    // Another word in a group, on one line, and after a comma
    let source = "def in rune: ash = 1\nwhen typing \"cast [n: rune]\", say \"Rune [n].\"\nwhen typing \"study\", def in rune: oak/elm = 2\n";
    let said = play(source, 1, &["cast ash", "cast elm", "study", "cast elm", "study", "cast oak"]);
    assert_eq!([&said[0], &said[3], &said[5]], ["Rune 1.", "Rune 2.", "Rune 2."], "{said:?}");
    assert_ne!(said[1], said[3]);

    // A guard, a level, and versions
    let source = "limit is 5\nwhen typing \"start\" {\n  def in command at statement: bid (n: number) provided n > limit = say \"[n] it is.\"\n  def in command: bid (n: number) = say \"Too low.\"\n}\nwhen typing \"cut\", limit is 1\n";
    let said = play(source, 1, &["start", "bid 3", "bid 7", "cut", "bid 3"]);
    assert_eq!(said[1..], ["Too low.", "7 it is.", "", "3 it is."]);
    let source = "def size of (n) = \"some\"\nwhen typing \"size\", say \"[size of 1], [size of 9], [size of 12]\"\nwhen typing \"grow\" {\n  let most be 8\n  def size of (n) when n > most = \"many\"\n  def size of (n) when n > most and n > 10 instead = \"lots\"\n}\n";
    let said = play(source, 1, &["size", "grow", "size", "grow", "size"]);
    assert_eq!([&said[0], &said[2], &said[4]], ["Some, some, some", "Some, many, lots", "Some, many, lots"], "{said:?}");

    // At the top level, a block counts for the lines after it. All of a
    // block is read before any of it runs, so not for the rest of itself
    assert_eq!(says("if 2 > 1 {\n  def (x) doubled = x * 2\n}\nif 2 > 1 {\n  def <[(x)]> = x doubled\n}\nsay 4 doubled\nsay <[5]>"), "8\n10\n");
    assert!(error("if 2 > 1 {\n  def (x) doubled = x * 2\n  say 4 doubled\n}").contains("I can't read this from \"doubled\""));
}

#[test]
fn def_in_a_block_has_the_same_mistakes() {
    assert!(error("when typing \"a\" {\n  def in command: b\n}").contains("a def needs = and what it means"));
    assert!(error("when typing \"a\" {\n  def in command at teatime: b = say 1\n}").contains("\"teatime\" is not a level"));
    assert!(error("when typing \"a\" {\n  def f (x) (x) = 1\n}").contains("two holes are called x"));
    assert!(error("when typing \"a\" {\n  def f (x: word) when x is 1 = 1\n}").contains("can only have holes that take values"));
    assert!(error("when typing \"a\" {\n  def in command: b = 5 > 3\n}").contains("can be tested, but not made true"));
    assert!(error("if true {\n  replace def frobnicate = 1\n}").contains("there is no \"frobnicate\" to replace"));
    assert!(error("when typing \"a\" {\n  def in command: b (x: word) = say y\n}").contains("can't read this"));
    // One written the other way is the same pattern, and `when typing` takes
    // the place of what there is, wherever it is run
    let said = play(&format!("{THINGS}def in command: pat (x: visible) = say \"One.\"\nwhen typing \"pat [x: visible]\", say \"Two.\""), 1, &["pat rug"]);
    assert_eq!(said, ["Two."]);
    assert!(error("if true {\n  @define(\"command\", \"b\", {say 1}, \"\", \"unless 1\", 1)\n}").contains("a test begins with"));
}

#[test]
fn putting_code_where_it_is_used_changes_nothing() {
    let zap = |source: &str| play(source, 1, &["zap"]).remove(0);
    let list = "L is [10, 3, 4, 1]\n";
    // Both sides do something, so which is first matters
    assert_eq!(zap(&format!("{list}when typing \"zap\", say (draw from L) - (draw from L) * (draw from L)")), "-2");
    // What a routine is given is worked out once, however often it is used
    assert_eq!(zap(&format!("{list}def thrice (x) = x + x + x\nwhen typing \"zap\", say \"[thrice (draw from L)], [draw from L]\"")), "30, 3");
    assert_eq!(zap(&format!("{list}def at call:doubled (x) = x + x\nwhen typing \"zap\", say \"[doubled (draw from L)], [draw from L]\"")), "20, 3");
    // And even if it isn't used at all
    assert_eq!(zap(&format!("{list}def at call:ignoring (x) = 7\nwhen typing \"zap\", say \"[ignoring (draw from L)], [draw from L]\"")), "7, 3");
    assert_eq!(zap(&format!("{list}def at call:if-so (x) or-else (y) = @if(x, x, y)\nwhen typing \"zap\", say \"[if-so 0 or-else (draw from L)], [draw from L]\"")), "10, 3");
    // It is worked out before the body changes anything
    assert_eq!(zap("n is 1\ndef bump by (x) {\n  n is 5\n  say x\n}\nwhen typing \"zap\", bump by (n + 1)"), "2");
    // A loop in a pattern keeps its name to itself
    assert_eq!(zap("def at call:tripled (x: closure) = @map([1, 2, 3], \"i\", {x})\nwhen typing \"zap\" {\n  for each i in [8, 9], say tripled i\n}"), "8, 8, and 8\n9, 9, and 9");
    // A closure that gives a closure is run only as often as it was
    let held = "def at call:held (x: closure) = @closure(x)\ndef at call:value of (x) = x\n";
    assert_eq!(zap(&format!("{held}when typing \"zap\", say \"[@type(held 5)], [@type(value of held 5)], [@type(@run(held held 5))]\"")), "Closure, number, closure");
}

#[test]
fn arithmetic_binds_as_usual() {
    assert_eq!(says("say 1 + 2 * 3 - 4"), "3\n");
    assert_eq!(says("say 10 - 3 - 2"), "5\n");
    assert_eq!(says("say (1 + 2) * 3"), "9\n");
    assert_eq!(says("say -2 + 5"), "3\n");
}

#[test]
fn a_property_can_have_an_inverse() {
    let pair = "owner is a property\nbelongings is the inverse of owner\n";
    let source = format!("{pair}The king is a person\nThe queen is a person\nThe crown is an item in the den\nThe ring is an item in the den\nThe orb is an item in the den\n\
        ring's owner is king\ncrown's owner is king\n\
        when king's belongings becomes empty, say \"Broke!\"\n\
        when typing \"give\", ring's owner is queen\nwhen typing \"rob\", crown's owner is nothing\nwhen typing \"back\", crown's owner is king\nwhen typing \"orb\", orb's owner is king\n\
        when typing \"who\", say \"King: [king's belongings]. Queen: [queen's belongings]. Orb: [orb's owner].\"\n\
        when typing \"add\", add orb to king's belongings\nwhen typing \"number\", orb's owner is 5");
    let said = play(&source, 1, &["who", "give", "rob", "undo", "who", "rob", "who", "back", "orb", "who", "add", "number"]);
    // Until play begins, in the order they were written, and then the latest first
    assert_eq!(said[0], "King: crown and ring. Queen: nothing. Orb: .");
    assert_eq!(said[2], "Broke!");
    assert_eq!(said[4], "King: crown. Queen: ring. Orb: .");
    assert_eq!(said[6], "King: nothing. Queen: ring. Orb: .");
    assert_eq!(said[9], "King: orb and crown. Queen: ring. Orb: king.");
    // Either end can be changed
    assert_eq!(said[10], "");
    assert!(said[11].contains("owner is in a relation, so it can only be an object or nothing"), "{}", said[11]);
    assert!(error("owner is a property\nThe king is a person\nking's owner is king\nbelongings is the inverse of owner").contains("before giving it to anything"));
    assert!(error(&format!("{pair}things is the inverse of owner")).contains("owner is already in a relation"));
    // It isn't inherited, and other pairs can go in a circle
    assert_eq!(says(&format!("{pair}dog is a subclass of item\nThe king is a person\ndog's owner is king\nRex is a dog\nking's owner is king\nsay type of Rex's owner\nsay king's owner")), "nothing\nking\n");
}

#[test]
fn location_is_a_property_like_any_other() {
    let source = "The box is an item in the den\nThe cup is an item in the box\nThe pea is an item in the cup\n\
        when the pea's location becomes the player, say \"Yours.\"\n\
        when typing \"grab\", pea's location is player\nwhen typing \"where\", say \"[pea's location], [cup's contents], [nothing's location], [count of nothing's contents]\"\n\
        when typing \"stuff\", box's location is pea\nwhen typing \"stow\", move box to cup";
    let said = play(source, 1, &["where", "stuff", "stow", "grab", "where", "i"]);
    assert_eq!(said[0], "Cup, pea, , 0");
    assert!(said[1].contains("the box's location can't lead back to itself"), "{}", said[1]);
    assert!(said[2].contains("the box's location can't lead back to itself"), "{}", said[2]);
    assert_eq!(said[3], "Yours.");
    assert_eq!(said[5], "You are carrying a pea.");
}

#[test]
fn a_story_can_add_levels() {
    // Just before *, just after it, and just before +, which are in order
    let defs = "level power is before multiplicative\nlevel digits is after multiplicative // like this\nlevel sum is before additive\n\
        def at power: (x) pow (y) = x * x\ndef at digits: (x) then (y) = x * 10 + y\ndef at sum: (x) plus (y) = x + y\n";
    assert_eq!(says(&format!("{defs}say 2 * 3 pow 2")), "18\n");
    assert_eq!(says(&format!("{defs}say 1 then 2 * 3")), "16\n");
    assert_eq!(says(&format!("{defs}say 1 plus 2 then 3")), "24\n");
    // One between a story's own
    assert_eq!(says(&format!("{defs}level close is before power\ndef at close: (x) up (y) = x + y\nsay 3 up 1 pow 2")), "16\n");
    for wrong in ["40", "b", "tight"] {
        let message = error(&format!("def at {wrong}: (x) plus (y) = x"));
        assert!(message.contains("is not a level; from the tightest, they are primary, postfix, call,"), "{message}");
    }
    assert!(error("def go (x: phrase up to 5) = x").contains("is not a level"));
    assert!(error("level power is before powder").contains("\"powder\" is not a level"));
    assert!(error("level call is before additive").contains("there is already a level called call"));
    assert!(error("level name is before primary").contains("nothing can group before primary"));
}

#[test]
fn bare_code_runs_now_and_braces_wait() {
    let source = "gold is a number\ngold is 5\nnow is a variable\nlater is a variable\nnow is gold\nlater is {gold}\ngold is 9\nsay now\nsay later";
    assert_eq!(says(source), "5\n9\n");
}

#[test]
fn let_names_something_for_the_rest_of_a_block() {
    let source = "gold is a number\ngold is 5\ncompile {\n  let gold be 1\n  gold += 1\n  let the big sum be gold * 10\n  if true {\n    gold is gold + 1\n    let gold be \"inner\"\n    say gold\n  }\n  say \"[gold] and [big sum]\"\n}\nsay gold";
    assert_eq!(says(source), "inner\n3 and 20\n5\n");
    // A name made later in a block hides nothing before it, or outside it
    assert!(error("compile {\n  say sum\n  let sum be 1\n}").contains("can't read this from \"sum\""));
    assert!(error("compile {\n  let sum be 1\n}\nsay sum").contains("can't read this from \"sum\""));
    assert!(error("let sum be 1").contains("a line of a block"));
    // One hiding another that could be changed can't be itself
    assert!(error("compile {\n  let x be 1\n  for each x in [2], x += 1\n}").contains("can't be changed"));
}

#[test]
fn each_time_round_and_each_call_has_a_let_of_its_own() {
    let source = "def factorial (n) {\n  let below be n - 1\n  if n < 2 {1} else {(factorial below) * (below + 1)}\n}\nsay factorial 10\nkept is a list\nfor each n in 1 to 3 {\n  let double be n * 2\n  add {double} to kept\n}\nfor each one in kept, say run one";
    assert_eq!(says(source), "3628800\n2\n4\n6\n");
}

#[test]
fn a_closure_waits_however_it_is_first_kept() {
    let source = "n is 1\nlater is {n * 10}\ndog is a subclass of item\nage, twice are properties\ncompile {\n  let soon be {n + 1}\n  let d be a new dog with age 4, twice {its age * 2} and description \"[it], [its age]\"\n  n is 5\n  say later\n  say soon\n  say d's twice\n  d's age is 6\n  say d's twice\n  say d's description\n}";
    assert_eq!(says(source), "50\n6\n8\n12\nDog, 6\n");
}

#[test]
fn an_event_can_be_met_before_and_after() {
    let source = "ringing is an event\nafter ringing, say \"after\"\nafter ringing and the lamp is lit, say \"lit\" instead\nbefore ringing, say \"before\"\nwhen ringing, say \"ding\"\nafter every turn, say \"tock\"\nwhen every turn, say \"tick\"\nbefore ringing and the cup is lit, stop\nwhen typing \"ring\", happen ringing\nwhen typing \"light [x: visible]\", x is lit";
    assert_eq!(guarded(source, &["ring", "ring", "light lamp", "ring", "light cup", "ring"]), [
        "before\nding\nafter\ntick\ntock", "before\nding\nafter\ntick\ntock", "tick\ntock", "before\nding\nlit\ntick\ntock", "tick\ntock", "tick\ntock",
    ]);
}

#[test]
fn what_let_made_lasts_as_long_as_it_can_be_asked_for() {
    let defs = "def greeting for (who) {\n  let name be \"[who]!\"\n  \"Hello, [name]\"\n}\n";
    assert_eq!(says(&format!("{defs}say greeting for \"Bob\"")), "Hello, Bob!\n");
    let left = |source: &str| {
        let source = source.to_string();
        with_stack(move || compile(&source).unwrap_or_else(|e| panic!("{e}")).0.cells.len())
    };
    assert_eq!(left("for each n in 1 to 5000 {\n  let x be n\n  x += 1\n}"), 0);
    // Those that got out are looked over now and then
    let some = left(&format!("{defs}for each n in 1 to 5000 {{\n  let x be text of greeting for n\n}}"));
    assert!(some < 300, "{some}");
}

#[test]
fn let_can_be_undone_and_used_while_matching() {
    let source = "note is a variable\nwhen typing \"start\" {\n  let n be 1\n  note is {\n    n += 1\n    n\n  }\n}\nwhen typing \"more\", say note\ndef doubled (n) {\n  let sum be n\n  sum += n\n  sum\n}\ndef in big: (n: number) provided doubled n > 10 = n\nwhen typing \"big [n: big]\", say \"big\"";
    assert_eq!(play(source, 1, &["start", "more", "more", "undo", "more", "big 6", "big 5"]), ["", "2", "3", "Undone.", "3", "big", "I don't understand that sentence."]);
}

#[test]
fn lists_can_be_made_and_changed() {
    let source = "L is a list\nadd 3 to L\nadd 1 to L\nadd 2 to L\nsay L\nremove 1 from L\nsay L\nsay draw from L\nsay L\nL is [5, \"five\", [1, 2]]\nsay count of L\nsay last of L\nsay item 2 of L\nsay count of []\nsay [2 to 4]\nsay count of [4 to 2]";
    assert_eq!(says(source), "3, 1, and 2\n3 and 2\n3\n2\n3\n1 and 2\nfive\n0\n2, 3, and 4\n0\n");
    let source = "L is [3, 1, 2]\nsay total of L\nsay highest of L\nsay lowest of L\nsay L sorted\nsay L sorted reversed\nsay L without 1\nsay [\"b\", \"C\", \"a\"] sorted\nsay smaller of 3 and 2\nsay larger of 3 and 2\nrepeat 2 times, say \"hey\"\nsay \"[[1, 2] listed]\"";
    assert_eq!(says(source), "6\n3\n1\n1, 2, and 3\n3, 2, and 1\n3 and 2\na, b, and C\n2\n3\nhey\nhey\n1 and 2\n");
    assert!(error("L is a list\nsay draw from L").contains("nothing left to draw"));
    assert!(error("say [1, \"a\"] sorted").contains("can't be put in order together"));
}

#[test]
fn text_can_be_asked_about() {
    let test = |test: &str| says(&format!("gold is 6\nblank is \"\"\nquote is \"[gold] coins[blank]\"\nif {test} {{\n  say 1\n}} else {{\n  say 0\n}}"));
    for yes in [
        "quote contains \"6 c\"", "\"hello\" contains \"ell\"", "\"[gold] coins\" contains gold", "\"Émile\" contains \"mile\"", "quote contains \"\"",
        "quote starts with \"6\"", "quote starts with gold", "quote ends with \"coins\"", "quote ends with \"[gold] coins\"",
        "not (quote starts with \"coins\")", "quote starts with \"6\" and quote ends with \"s\"", "lowercase \"HELLO\" starts with \"he\"",
        "\"\" is empty", "\"[blank]\" is empty", "quote is not empty", "[] is empty", "nothing is empty", "[\"\"] is not empty",
        // A list still has whole items
        "[\"6 coins\"] contains quote",
    ] {
        assert_eq!(test(yes), "1\n", "{yes}");
    }
    for no in ["quote contains \"Coins\"", "quote starts with \"coins\"", "quote ends with \"6\"", "\"a\" starts with \"ab\"", "[\"hello\"] contains \"ell\"", "nothing contains \"\"", "\"[blank].\" is empty"] {
        assert_eq!(test(no), "0\n", "{no}");
    }
    assert!(error("if 5 contains 5, say 1").contains("@contains needs a list or text and was given a number"));
    assert!(error("if 5 is empty, say 1").contains("@is-empty needs a list or text and was given a number"));
    assert!(error("\"ab\" starts with \"a\"").contains("made true"));

    // In a guard and a rule, of what was typed
    let source = "when typing \"say [words: rest]\", say reply to words\ndef reply to (words) = \"What?\"\ndef reply to (words) when words contains \"please\" = \"Certainly.\"\ndef reply to (words) when words ends with \"!\" = \"No need to shout.\"";
    assert_eq!(play(source, 1, &["say hello", "say yes please now", "say hello!"]), ["What?", "Certainly.", "No need to shout."]);
}

#[test]
fn shuffling_keeps_everything_and_goes_with_the_dice() {
    let source = "L is [1 to 20]\nwhen typing \"shuffle\" {\n  shuffle L\n  say L\n}\nwhen typing \"sort\", say L sorted";
    let answers = play(source, 1, &["sort", "shuffle", "sort", "undo", "undo", "shuffle"]);
    assert_eq!(answers[0], answers[2]);
    assert_ne!(answers[0], answers[1]);
    assert_eq!(answers[1], answers[5]);
}

#[test]
fn things_can_be_made_with_properties_and_listed_by_them() {
    let source = "card is a subclass of entity\nsuit, rank and worth are properties\nred, shiny are adjectives\ncard's worth is 1\ntotal score is 5\nL is a list\nfor each n in 1 to 3 {\n  add a new card with rank n + 1, suit \"s[n]\" and worth n * 10 to L\n}\nadd a new card with rank 9 to L\nsay total worth of L\nsay highest rank of L\nsay every suit of (L sorted by rank reversed)\nsay (first of (L sorted by worth))'s rank\nif L contains a card whose worth is 20, say \"yes\"\nif L contains a card whose worth > 30, say \"no\"\nif L contains a card whose suit is \"s3\", say \"s3\"\nsay total score";
    assert_eq!(says(source), "61\n9\n, s3, s2, and s1\n9\nyes\ns3\n5\n");
}

#[test]
fn a_thing_made_in_play_can_be_given_a_name() {
    let source = "dog is a subclass of item\nsword is a subclass of item\nage is a property\ndef initialize (x) when x is a dog = say \"Here is [the x], [its age].\"\ndef initialize (x) when x is a sword = say \"Here is [the it].\"\nwhen typing \"buy [words: rest]\", move (a new dog with name words, article \"\" and age 1 + 2) to the den\nwhen typing \"forge\", move (a new sword with name \"rusty sword\") to the den\nwhen typing \"smith\", move (a new sword with name \"old [\"iron\"] sword\" and age 9) to the den\nwhen typing \"adopt\", move (a new dog with name \"Fido\" and article \"\") to the den";
    let answers = play(source, 1, &["buy Old Yeller", "forge", "smith", "adopt", "look", "take yeller", "take rusty sword", "take old sword", "undo", "i"]);
    assert_eq!(answers[..4], ["Here is Old Yeller, 3.", "Here is the rusty sword.", "Here is the old iron sword.", "Here is Fido, ."]);
    assert!(answers[4].ends_with("You can see Fido, an old iron sword, a rusty sword, and Old Yeller here."), "{}", answers[4]);
    assert_eq!(answers[5..], ["Taken.", "Taken.", "Taken.", "Undone.", "You are carrying a rusty sword and Old Yeller."]);
}

#[test]
fn a_name_is_a_property() {
    let source = "The sword is an item in the den\nwhen typing \"doom\", the sword's name is \"blade of [\"doom\"]\"\nwhen the sword's name becomes \"blade of doom\", say \"Doom!\"\nwhen typing \"ask\", say \"[sword's name], [the sword]\"\nwhen typing \"clear\", the sword's name is \"\"";
    let answers = play(source, 1, &["ask", "doom", "ask", "take sword", "take blade", "restart", "doom", "undo", "ask", "clear"]);
    assert_eq!(answers[0], "Sword, the sword");
    assert_eq!(answers[1], "Doom!");
    assert_eq!(answers[2], "Blade of doom, the blade of doom");
    assert_eq!(answers[4], "Taken.");
    assert_eq!(answers[6..9], ["Doom!", "Undone.", "Sword, the sword"]);
    assert!(answers[9].contains("can't be empty"), "{}", answers[9]);
    assert_eq!(says("The sword is an item\nthe sword's name is \"axe\"\nsay \"[a sword]\"\nsay \"[the sword]\""), "An axe\nThe axe\n");
}

#[test]
fn an_empty_article_is_none() {
    // Those declared with one keep it, and so do those with no name of
    // their own, whatever a class says of names in it
    let source = "guard is a subclass of person\nThe cook is a person\nBob is a person\nThe Rock is an item\nthe Rock's article is \"\"\n\
        x is a new person\ny is a new guard\nz is a new guard with name \"Ada\"\nw is a new person with name \"captain\" and article nothing\n\
        each of [cook, Bob, Rock, x, y, z, w] as one, say \"([the one], [a one])\"";
    assert_eq!(says(source), "(the cook, a cook)\n(Bob, Bob)\n(Rock, Rock)\n(the person, a person)\n(the guard, a guard)\n(Ada, Ada)\n(the captain, a captain)\n");
    // A class is declared with no article, but that isn't about its members
    let source = "dog is a subclass of item\nx is a new dog with name \"mutt\"\nsay \"([the x])\"\ncat is a subclass of item\ncat's article is \"\"\ny is a new cat with name \"Tom\"\nsay \"([the y])\"\nThe cook is a person\nthe cook's name is \"Bob\"\nsay \"([the cook])\"";
    assert_eq!(says(source), "(the mutt)\n(Tom)\n(Bob)\n");
}

#[test]
fn source_can_use_what_something_is_also_called() {
    // Above the line that says so as well, and where things are declared
    let source = "The box is a container in the bedroom\nThe large bedroom is a room\nthe large bedroom is also called \"bedroom\" // for short\nThe hall is north of the bedroom\nThe hall is a room\nsay \"[the bedroom], [bedroom's contents]\"\nif the box is in the bedroom, say 1\nif the way n from bedroom is hall, say 2";
    assert_eq!(says(source), "The large bedroom, box\n1\n2\n");
    // Anything declared by that name comes first
    assert_eq!(says("n is 5\nsay n\nThe lamp is an item\nthe lamp is also called \"light\"\nThe light is an item\nsay light"), "5\nlight\n");
    // One name for two is only for the player
    let two = "The red pen is an item in the den\nThe blue pen is an item in the den\nthe red pen is also called \"biro\"\nthe blue pen is also called \"biro\"\n";
    assert!(error(&format!("{two}say biro")).contains("can't read"));
    assert!(play(two, 1, &["take biro"])[0].contains("red pen"));
    // Nothing is made by it
    assert!(error("the lmap is also called \"light\"").contains("can't read"));
}

#[test]
fn contents_are_listed_newest_first() {
    let source = "The cup is an item in the den\nThe lamp is an item in the den\nThe coin is an item in the den";
    let answers = play(source, 1, &["look", "take cup", "take coin", "take lamp", "i", "drop coin", "drop cup", "look", "undo", "undo", "undo", "i"]);
    assert!(answers[0].ends_with("You can see a cup, a lamp, and a coin here."), "{}", answers[0]);
    assert_eq!(answers[4], "You are carrying a lamp, a coin, and a cup.");
    assert!(answers[7].ends_with("You can see a cup and a coin here."), "{}", answers[7]);
    assert_eq!(answers[11], "You are carrying a lamp, a coin, and a cup.");
}

#[test]
fn a_variable_is_declared_by_setting_it_at_the_top_level() {
    assert_eq!(says("gold is 5\nThe big sum is gold * 2\nsay the big sum\ngold is 6\nsay gold\nL is []\nadd 3 to L\nsay L"), "10\n6\n3\n");
    // It is known before that line, and can wait for one further down
    assert_eq!(play("when typing \"count\", say later\nlater is {gold + 1}\ngold is 5", 1, &["count"]), ["6"]);
    let roll = play("the dice are fixed\nroll is a random number from 5 to 5\ndog is a subclass of item\npet is a new dog with name \"Rex\"\nflag is (roll is 5)\nwhen typing \"roll\", say \"[roll], [pet], [flag]\"", 1, &["roll"]);
    assert_eq!(roll, ["5, Rex, true"]);
    // A thing or property of that name can be declared after it is used
    assert_eq!(says("The lamp is lit\nThe lamp is an item\nlit is an adjective\nif the lamp is lit, say 1"), "1\n");
    // Only a value will do, so that a slip isn't a new variable
    let slips = "The lamp is an item in the den\nlit is an adjective\ndef (x) is fierce = x is lit\nweight is a property\n";
    for line in ["the lmap is lit", "the lmap is in the den", "the lmap is fierce", "the lmap is not lit", "lmap is weight", "lmap is 5 +", "lmap is glod", "lmap + 1 is 5", "lmap is glod or lamp is 2"] {
        assert!(error(&format!("{ROOM}{slips}{line}")).contains("can't read this"), "{line}");
    }
    // Inside code, a name has to be known
    assert!(error("gold is 5\nwhen typing \"x\", glod is 6").contains("can't read this from \"glod"));
    assert!(error("gold is 5\ndef reset {\n  glod is 6\n}").contains("can't read this from \"glod"));
    assert!(error("gold is 5\nif glod is 6, say 1").contains("can't read this from \"glod"));
}

#[test]
fn blackjack_can_be_played_for_a_long_time() {
    let answers = with_stack(|| {
        let mut vm = Vm::default();
        vm.compile_text(include_str!("../games/blackjack.cas"), "blackjack.cas").unwrap_or_else(|e| panic!("{}", e.join("\n")));
        let (mut game, _) = Game::start(from_file(vm.world), 1, "unused.sav".into());
        (0..40).flat_map(|_| ["bet 1", "hit", "stand"]).map(|line| game.turn(line)).collect::<Vec<_>>()
    });
    let all = answers.join("");
    assert!(!all.contains("wrong"), "{all}");
    for end in ["Bust!", "You win!", "You lose.", "It's a draw."] {
        assert!(all.contains(end), "no {end}");
    }
}

#[test]
fn quotes_wait_to_be_said() {
    let source = "gold is a number\ngold is 5\nnote is a variable\nfixed note is a variable\nnote is \"[gold] coins\"\nfixed note is text of note\ngold is 9\nsay note\nsay fixed note";
    assert_eq!(says(source), "9 coins\n5 coins\n");
}

#[test]
fn a_comma_and_braces_are_the_same_tail() {
    let source = "n is a number\nwhile n<3, n += 1\nsay n\nwhile n<5 {\n  n += 1\n}\nsay n";
    assert_eq!(says(source), "3\n5\n");
}

#[test]
fn is_asks_in_a_condition_and_tells_elsewhere() {
    let source = "n is a number\nif n is 5, say \"five\"\nif (n is 0) and not (n is 5), say n\nn is 5\nif n is 5, say \"five\"";
    assert_eq!(says(source), "0\nfive\n");
}

const TRUNK: &str = "age is a property\nThe trunk is a container\nlit is an adjective\n";

#[test]
fn one_def_can_be_told_and_asked() {
    let source = format!("{TRUNK}def (x) is secure = x is locked and x is not open\nthe trunk is open\nif trunk is secure, say 1\nthe trunk is secure\nif trunk is secure, say 2\nif trunk is locked and trunk is not open, say 3\ndef (x) is dark = x is not lit\nthe trunk is not dark\nif trunk is lit, say 4\nthe trunk is dark\nif trunk is lit, say 5\nBob is a person\nBob has the trunk\nif trunk is in Bob, say 6\nthe trunk's location is nothing\nif Bob has the trunk, say 7");
    assert_eq!(says(&source), "2\n3\n4\n6\n");
    // Both can't be made so at once by making neither so
    assert!(error(&format!("{TRUNK}def (x) is secure = x is locked and x is not open\nthe trunk is not secure")).contains("can't be made false"));
    // "and" is after "is", so what is kept needs brackets
    assert_eq!(says("up to it is a bool\nready is a bool\nup to it is true\nready is (up to it and not up to it)\nif ready, say 1\nready is (up to it and true)\nif ready, say 2"), "2\n");
}

#[test]
fn a_def_of_what_something_is_works_wherever_is_does() {
    let source = "The anvil is an item in the den\nThe feather is an item in the den\nweight is a property\nan entity's weight is 1\nthe anvil's weight is 20\ndef (x) is heavy = x's weight > 10\nwhen the feather becomes heavy, say \"It sags.\"\nwhen taking a heavy item, say \"Oof.\"\nwhen typing \"soak\", the feather's weight is 30\nwhen typing \"dry\", the feather's weight is 1\nwhen typing \"test\" {\n  if feather is heavy, say 1\n  if feather is not heavy, say 2\n  if an item that is not heavy other than the player is in the den, say 3\n  say count of (contents of den where it is heavy)\n  if feather was heavy in the last 3 turns, say 4\n  if contents of den contains an item whose weight >= 20, say 5\n  if anvil is a heavy item, say 6\n}";
    assert_eq!(play(source, 1, &["test", "soak", "take feather", "test", "dry", "test"]), [
        "2\n3\n1\n5\n6", "It sags.", "Oof.\nTaken.", "1\n1\n4\n5\n6", "", "2\n1\n4\n5\n6",
    ]);
}

#[test]
fn what_can_only_be_evaluated_is_not_a_statement() {
    let wrong = |source: &str| error(&format!("{TRUNK}gold is a number\n{source}"));
    for (line, about) in [("gold > 5", "made true"), ("gold is 1 or gold is 2", "made true"), ("gold + 1 is 5", "not changed"), ("not (gold is 5)", "made false")] {
        // At once, in a routine nothing uses, and in one that waits
        assert!(wrong(line).contains(about), "{line}");
        let message = wrong(&format!("def wave {{\n  say 1\n  {line}\n  say 2\n}}"));
        assert!(message.starts_with("test.cas:8:") && message.contains(about), "{line}: {message}");
        let message = wrong(&format!("when typing \"wave\" {{\n  if true {{\n    {line}\n  }}\n}}"));
        assert!(message.starts_with("test.cas:8:") && message.contains(about), "{line}: {message}");
        assert!(wrong(&format!("when typing \"wave\", {line}")).contains(about), "{line}");
    }
    assert!(wrong("when typing \"x\", someone takes the trunk").contains("needs a particular one"));
}

#[test]
fn what_returns_no_value_is_not_an_expression() {
    let wrong = |source: &str| error(&format!("{TRUNK}gold is a number\n{source}"));
    assert!(wrong("when typing \"x\" {\n  if move trunk to player, say 1\n}").contains("returns no value"));
    assert!(wrong("def shout (words) = say \"[words]!\"\nwhen typing \"x\", say (shout 2) + 3").contains("returns no value"));
    let reset = "def reset {\n  gold is 0\n  the trunk is open\n}\n";
    assert_eq!(says(&format!("{TRUNK}gold is a number\ngold is 4\n{reset}reset\nsay gold")), "0\n");
    assert!(wrong(&format!("{reset}when typing \"x\" {{\n  if reset, say 1\n}}")).contains("only return whether the last one is"));
}

#[test]
fn a_routine_groups_tightly() {
    assert_eq!(says("def twice (n) = n * 2\nsay twice 5 - 1\nsay 3 * twice 5\nsay twice twice 2"), "9\n30\n8\n");
    // unless it says otherwise, and what replaces it groups as it did
    let loose = "def at statement: twice (n) = n * 2\n";
    assert_eq!(says(&format!("{loose}say twice 5 - 1")), "8\n");
    assert_eq!(says(&format!("{loose}replace def twice (n) = n * 3\nsay twice 5 - 1")), "12\n");
    assert_eq!(says(&format!("{loose}replace def at call: twice (n) = n * 3\nsay twice 5 - 1")), "14\n");
    assert_eq!(says("def twice (n: phrase up to postfix) = n * 2\nsay twice 5 - 1"), "9\n");
}

#[test]
fn versions_are_chosen_by_value() {
    let source = "def at statement: size (n) = \"small\"\ndef size (n) when n > 5 = \"big\"\nsay size 3\nsay size 5 + 1";
    assert_eq!(says(source), "small\nbig\n");
    let message = error("def at call: size (n) = \"small\"\ndef at statement: size (n) when n > 5 = \"big\"");
    assert!(message.contains("is at another level at test.cas:"), "{message}");
    let message = error("def size (n: closure) when n > 5 = \"big\"");
    assert!(message.contains("(n) has a kind"), "{message}");
    // A guard is about how it is read, and works in ordinary code too
    let source = "def half (n) provided n mod 2 is 0 = n / 2\ndef half (n) provided n mod 2 is 1 = \"none\"\nsay half 4\nsay half 5";
    assert_eq!(says(source), "2\nnone\n");
}

const BEASTS: &str = "dog is a subclass of item\npuppy is a subclass of dog\nRex is a dog\nSpot is a puppy\nThe cat is an item\n";

#[test]
fn a_blank_in_a_template_can_be_filled_in() {
    let start = "use stdlib.cai\nThe den is a room\nplay begins here\ndog is a subclass of item\nage is a property\nRex is a dog in the den\n\
        plaque is \"Here lies [it].\"\n";
    assert_eq!(says(&format!("{start}Rex's age is 3\nsay plaque filled with \"Bob\"\nsay plaque filled with (2 + 3)\nsay \"[The it] is [it's age].\" filled with Rex\nsay plaque filled with \"Ann\"")),
        "Here lies Bob.\nHere lies 5.\nRex is 3.\nHere lies Ann.\n");
    // It is text from then on
    assert_eq!(says(&format!("{start}gold is 5\nnote is \"[it]: [gold]\" filled with \"Gold\"\ngold is 6\nsay note")), "Gold: 5\n");
}

#[test]
fn a_class_after_of_is_all_of_it() {
    let start = "use stdlib.cai\nThe den is a room\nplay begins here\nship is a subclass of item\nlit is an adjective\nhull is a property\n\
        The Wren is a ship in the den\nThe Gull is a ship in the Wren\nthe Gull is lit\nthe Wren's hull is 4\nthe Gull's hull is 9\nL is [5, 6, 7]\n\
        def (x) is weak = x's hull < 5\ndef number of ships having (what: property) = 1\ndef at gathering: average of (items) = total of items / count of items\n\
        def at gathering: average (what: property) of (items) = average of (each of members of items as one, @peek(@property-address(one, what)))\n";
    for (code, wanted) in [
        ("count of ships", "2"),
        ("count of lit ships", "1"),
        ("count of ships in the den", "1"),
        ("count of ships within the den", "2"),
        ("count of the ships within the den", "2"),
        ("count of ships where lit", "1"),
        ("count of ships that are lit", "1"),
        ("count of ships whose hull is 9", "1"),
        ("count of ships whose hull > 3 and hull < 9", "1"),
        ("first of ships where lit", "Gull"),
        ("last of ships", "Gull"),
        ("random item of lit ships", "Gull"),
        ("every hull of ships", "4 and 9"),
        ("total hull of ships", "13"),
        ("total hull of lit ships", "9"),
        ("highest hull of ships in the den", "4"),
        ("lowest hull of ships", "4"),
        // Any list can be narrowed there, and a routine's own words come first
        ("count of L where it > 5", "2"),
        ("first of L where it > 5", "6"),
        ("last of (L sorted)", "7"),
        ("count of contents of the den where lit", "0"),
        ("count of ships's contents where lit", "0"),
        ("count of the Wren's contents that are lit", "1"),
        ("first of the Wren's contents whose hull > 3", "Gull"),
        ("contents of the Wren where lit", "Gull"),
        ("L without first of L", "6 and 7"),
        ("L where it > 5 and it < 7", "6"),
        ("count of characters of first of [\"abc\", \"d\"]", "3"),
        ("average of L", "6"),
        ("average of L + 1", "7"),
        ("average of L where it > 5", "6"),
        ("average hull of ships whose hull > 4", "9"),
        // What can be done to it is still done to the whole
        ("count of ships + 1", "3"),
        ("count of lit ships * 5", "5"),
        ("total hull of ships - 3", "10"),
        // As it was with "all", and for a list
        ("count of all ships within the den + 1", "3"),
        ("total hull of all lit ships", "9"),
        ("count of L", "3"),
        ("count of L + 1", "4"),
        ("last of L", "7"),
    ] {
        assert_eq!(says(&format!("{start}say {code}")).trim_end(), wanted, "{code}");
    }
    assert_eq!(says(&format!("{start}if count of lit ships > 0 and count of ships is 2, say \"yes\"")), "yes\n");
    // A condition ends at an adjective, as that isn't more or less than anything
    for test in [
        "count of ships where lit > 0",
        "count of ships where lit is 1",
        "count of ships that are lit < 2",
        "count of ships where hull > 3 and lit is 1",
        "count of all ships where lit > 0",
        "count of ships where weak > 0",
        "count of contents of the Wren where lit >= 1",
        "first of ships where lit is the Gull",
        "count of ships where lit > 0 and count of ships is 2",
        "average hull of ships where lit > 8",
        // Nor is a comparison
        "count of ships where hull > 3 > 1",
        "count of ships where hull is 4 is 1",
        "count of ships where its lit > 0",
        "count of ships where it's lit > 0",
        "count of ships where it.lit > 0",
        "count of L where it > 5 < 3",
        "count of L where it > 5 + 1 is 1",
        "(count of ships where hull > 0) > 1",
        "(5 > 3) is true",
        // A routine that is given an adjective can come to a number
        "number of ships having lit is 1",
        "number of ships having lit > 0",
    ] {
        assert_eq!(says(&format!("{start}if {test} {{say \"yes\"}} else {{say \"no\"}}")), "yes\n", "{test}");
    }
    assert_eq!(says(&format!("{start}say ships where lit is true")), "Gull\n");
    assert!(error(&format!("{start}if the Wren's lit > 3, say 1")).contains("can't read this from \", say 1"));
    // Something else called that is what it means
    assert_eq!(says(&format!("{start}ships is [1, 2, 3, 4]\nsay count of ships")), "4\n");
    assert_eq!(says(&format!("{start}if true {{\n  let ships be [1, 2, 3]\n  say count of ships\n}}")), "3\n");
}

#[test]
fn a_version_can_say_instead_at_either_end() {
    let start = "use stdlib.cai\nThe den is a room\nplay begins here\nThe cup is an item in the den\nThe pin is an item in the den\ndef inspect (x) = say \"general\"\n";
    let ways = [
        "when x is the cup instead = say \"mine\"",
        "when x is the cup = say \"mine\" instead",
        "when x is the cup = say \"mine\"  instead // as it says",
        "when x is the cup instead {\n  say \"mine\"\n}",
        "when x is the cup {\n  say \"mine\"\n} instead",
        "when x is the cup {\n  say \"mine\" // not instead\n} instead // of that",
    ];
    for way in ways {
        assert_eq!(says(&format!("{start}def inspect (x) {way}\ninspect the pin\ninspect the cup")), "general\nmine\n", "{way}");
        // The same in a block, where the version is there from the next line
        assert_eq!(says(&format!("{start}if true {{\n  def inspect (x) {way}\n}}\ninspect the pin\ninspect the cup")), "general\nmine\n", "in a block: {way}");
        // Wherever it says so, it is the same version
        for other in [ways[1], ways[3]] {
            assert!(error(&format!("{start}def inspect (x) {way}\ndef inspect (x) {other}")).contains("already defined"), "{way}");
            assert_eq!(says(&format!("{start}def inspect (x) {way}\nreplace def inspect (x) {}\ninspect the cup", other.replace("mine", "new"))), "new\n", "{way}");
        }
    }
    // Only the last word counts, and only outside a quote
    for way in ["when x is the cup = say \"mine instead\"", "when x is the cup {\n  say \"mine instead\"\n}"] {
        assert_eq!(says(&format!("{start}def inspect (x) {way}\ninspect the cup")), "general\nmine instead\n", "{way}");
    }
    // Once is enough, and one that isn't a version has nothing to be instead of
    assert!(error(&format!("{start}def inspect (x) when x is the cup instead = say \"mine\" instead")).contains("can't read this from \"instead\""));
    assert!(error(&format!("{start}def look at (x) = say \"mine\" instead\nlook at the cup")).contains("can't read this from \"instead\""));
}

#[test]
fn a_routine_can_have_versions() {
    let defs = "def noise of (x) = \"a grunt\"\ndef noise of (beast) when beast is a puppy = \"a yip\"\ndef noise of (x) when x is a dog = \"a bark\"\n";
    let ask = "say noise of cat\nsay noise of Rex\nsay noise of Spot";
    assert_eq!(says(&format!("{BEASTS}{defs}{ask}")), "a grunt\na bark\na yip\n");
    assert_eq!(says(&format!("{BEASTS}{ask}\n{defs}")), "a grunt\na bark\na yip\n");
    // Told, all that fit happen, from the general to the particular
    let defs = "def greet (x) = say \"Hello.\"\ndef greet (x) when x is a puppy = say \"Aww.\"\ndef greet (x) when x is a dog = say \"Good dog.\"\n";
    let tell = "greet cat\nsay \"-\"\ngreet Rex\nsay \"-\"\ngreet Spot";
    assert_eq!(says(&format!("{BEASTS}{defs}{tell}")), "Hello.\n-\nHello.\nGood dog.\n-\nHello.\nGood dog.\nAww.\n");
    let defs = defs.replace("when x is a dog =", "when x is a dog instead =");
    assert_eq!(says(&format!("{BEASTS}{defs}{tell}")), "Hello.\n-\nGood dog.\n-\nGood dog.\nAww.\n");
    // A fact is made so in one way, the closest
    let source = "loud is an adjective\nfluffy is an adjective\ndef (x) is happy = x is loud\ndef (x) is happy when x is a dog = x is fluffy\nRex is happy\ncat is happy\nif Rex is loud, say 1\nif Rex is fluffy, say 2\nif cat is loud, say 3\nif Rex is happy, say 4\nRex is not happy\nif Rex is not happy, say 5";
    assert_eq!(says(&format!("{BEASTS}{source}")), "2\n3\n4\n5\n");
    assert!(error(&format!("{BEASTS}{defs}def greet (y) = say 1")).contains("already defined"));
    let message = error(&format!("{BEASTS}{defs}def greet (x) when x is a puppy = say 1"));
    assert!(message.contains("already defined"), "{message}");
    assert_eq!(says(&format!("{BEASTS}{defs}replace def greet (x) = say \"Hi.\"\ngreet cat")), "Hi.\n");
}

#[test]
fn an_article_is_not_a_description_where_a_thing_is_made() {
    let source = "A beast is a subclass of item\nA beast is fixed\nAn ox is a beast\nif ox is fixed, say 1\nif a beast is fixed, say 2\nif a beast is lit, say 3\nlit is an adjective";
    assert_eq!(says(source), "1\n2\n");
}

#[test]
fn a_loop_can_be_only_its_name() {
    assert_eq!(says("n is a number\nL is [{n += 1}, {n += 2}]\nfor each h in L, h\nsay n"), "3\n");
}

#[test]
fn a_command_does_not_hide_a_variable_by_its_words() {
    assert_eq!(play("chips is 5\nwhen typing \"chips\", say chips", 1, &["chips"]), ["5"]);
}

#[test]
fn an_action_is_a_value_where_one_is_wanted() {
    let source = "for each act in [taking, dropping], say act\nact is the action taking\nif taking is act, say 1\nif taking, say 2";
    assert_eq!(says(source), "taking\ndropping\n1\n");
}

#[test]
fn was_not_denies_that_it_was() {
    let source = "when typing \"flash\" {\n  the lamp is lit\n  the lamp is not lit\n}\nevery turn {\n  if the lamp was not lit, say \"dark\"\n  if the lamp has not been lit, say \"never\"\n  if the player has not taken the lamp, say \"left\"\n}";
    assert_eq!(guarded(source, &["wait", "flash", "take lamp"]), ["Time passes.\ndark\nnever\nleft", "left", "Taken.\ndark"]);
}

const CREW: &str = "Vox is a person in the den\nVox's pronouns are she\nVox's description is \"[They look] tired. [Their] hat is red.\"\n\
    Zed is a person in the den\nZed's pronouns are [\"xe\", \"xem\", \"xyr\", \"xyrs\", \"xemself\"]\n\
    Kim is a person in the den\nThe guards is a person in the den\nThe guards's pronouns are plural\nSome milk is an item in the den\n";

#[test]
fn pronouns_and_verbs_go_with_whoever_they_are_about() {
    let source = format!("{CREW}when typing \"all\" {{\n  for each who in [Vox, Zed, Kim, guards, player, milk] {{\n    say \"[The who opens] [the who's] bag. [They don't] know [them], so [who.their] bag is [theirs]; [who.they slowly pat] [themself].\"\n  }}\n}}");
    assert_eq!(play(&source, 1, &["all"]), ["Vox opens Vox's bag. She doesn't know her, so her bag is hers; she slowly pats herself.\n\
        Zed opens Zed's bag. Xe doesn't know xem, so xyr bag is xyrs; xe slowly pats xemself.\n\
        Kim opens Kim's bag. They don't know them, so their bag is theirs; they slowly pat themself.\n\
        The guards open the guards' bag. They don't know them, so their bag is theirs; they slowly pat themselves.\n\
        You open your bag. You don't know you, so your bag is yours; you slowly pat yourself.\n\
        The milk opens the milk's bag. It doesn't know it, so its bag is its; it slowly pats itself."]);
}

#[test]
fn a_verb_can_be_contracted_onto_a_pronoun() {
    let source = format!("{CREW}when typing \"all\" {{\n  for each who in [Vox, Zed, Kim, guards, player, milk] {{\n    say \"[about who][They're] here, [they've] sat, [they'll] go and [they'd] stay. [Who.they're slowly leaving][, and wave].\"\n  }}\n}}");
    assert_eq!(play(&source, 1, &["all"]), ["She's here, she's sat, she'll go and she'd stay. She's slowly leaving, and waves.\n\
        Xe's here, xe's sat, xe'll go and xe'd stay. Xe's slowly leaving, and waves.\n\
        They're here, they've sat, they'll go and they'd stay. They're slowly leaving, and wave.\n\
        They're here, they've sat, they'll go and they'd stay. They're slowly leaving, and wave.\n\
        You're here, you've sat, you'll go and you'd stay. You're slowly leaving, and wave.\n\
        It's here, it's sat, it'll go and it'd stay. It's slowly leaving, and waves."]);
}

#[test]
fn a_routine_takes_more_if_it_could_not_take_less() {
    let split = "\"b a c\" split by \" \"";
    assert_eq!(says(&format!("say first of {split}\nsay count of {split} + 1\nsay last of {split}")), "b\n4\nc\n");
    assert_eq!(play(&format!("when typing \"go\", say first of {split}"), 1, &["go"]), ["b"]);
    assert_eq!(says(&format!("say count of {split} where it is \"a\"\nif first of {split} is \"b\", say \"yes\"")), "1\nyes\n");
    // What could take less still does
    assert_eq!(says("L is [[2, 1], [4, 3]]\nsay first of L sorted\nsay lowercase \"A B\" split by \" \"\nsay characters of \"ab\" reversed joined by \"\""), "1 and 2\na and b\nba\n");
    // And if nothing would do, it is still a mistake
    error("say first of \"b a\" with \"b\" as \"c\"");
}

#[test]
fn a_routine_can_go_before_a_property_that_something_has() {
    let things = "The Red Lamp is an item\nThe coin is an item\nThe Axe is an item\nheavy is an adjective\nthe coin is heavy\nnote is a property\nthe coin's note is \"  Old. \"\nLamps is [Red Lamp, coin, Axe]\n\
        def shouted (x) = \"[x]!\"\n";
    let told = |source: &str| says(&format!("{things}{source}"));
    assert_eq!(told("say the Red Lamp's lowercase name\nsay the coin's shouted trimmed uppercase note"), "red lamp\nOLD.!\n");
    assert_eq!(told("say \"[the coin's uppercase name] and [all items whose lowercase name is \"red lamp\"]\""), "COIN and Red Lamp\n");
    // It is the same wherever a property could be
    for condition in ["whose lowercase name is \"coin\"", "where its lowercase name is \"coin\"", "whose lowercase name is \"coin\" and heavy", "whose uppercase name is \"COIN\" and whose lowercase name is \"coin\""] {
        assert_eq!(told(&format!("say all items {condition}\nif there is an item {condition}, say \"yes\"\nsay count of Lamps {condition}")), "coin\nyes\n1\n", "{condition}");
    }
    assert_eq!(told("say Lamps sorted by lowercase name\ngem is a subclass of item\nRuby is a gem\nOpal is a gem\nsay each gem's uppercase name"), "Axe, coin, and Red Lamp\nRUBY and OPAL\n");
    // And after a dot, unless it is something to do
    assert_eq!(told("say Red Lamp.lowercase name\nsay \"[coin.shouted trimmed uppercase note] [(Lamps where it.lowercase name is \"axe\")]\"\nif coin.uppercase name is \"COIN\", say coin.name"), "red lamp\nOLD.! Axe\ncoin\n");
    let source = "The den is a room\nplay begins here\nThe lamp is an item in the den\ndef take (x) = \"[x] taken\"\nwhen typing \"go\" {\n  player.take lamp\n  say lamp.take name\n}";
    assert_eq!(play(source, 1, &["go"]), ["Taken.\nlamp taken"]);
    // One with those very words comes first
    assert_eq!(told("def (x)'s lowercase name = 6\nsay the coin's lowercase name"), "6\n");
    assert!(error(&format!("{things}the coin's lowercase name is \"x\"")).contains("can be read, but not changed"));
}

#[test]
fn nouns_and_verbs_go_with_the_last_number() {
    let source = "the plural of cherub is cherubim\nthe plural of man at arms is men at arms\ncoins is 0\ndef gauge = \"[coins] coin[s]\"\n\
        def tally (n) {\n  coins is n\n  say \"[gauge] [is] here, [coins] box[s] [are] and [coins] lady[s] [is/are]. [coins] cherub[s] [haven't] sung to [coins] man at arms[s].\"\n  \
        say \"There [was for coins] [coins] of my [count of [1, 2]] hat[s]. Person[s for coins] [if coins > 0]fish[s for coins] bat[s for coins][end if].\"\n  say \"Coin[s for coins]\"\n}\n\
        tally 1\ntally 3\ntally 0";
    assert_eq!(says(source), "1 coin is here, 1 box is and 1 lady is. 1 cherub hasn't sung to 1 man at arms.\nThere was 1 of my 2 hats. Person fish bat.\nCoin\n\
        3 coins are here, 3 boxes are and 3 ladies are. 3 cherubim haven't sung to 3 men at arms.\nThere were 3 of my 2 hats. People fish bats.\nCoins\n\
        0 coins are here, 0 boxes are and 0 ladies are. 0 cherubim haven't sung to 0 men at arms.\nThere were 0 of my 2 hats. People .\nCoins\n");
}

#[test]
fn a_number_is_only_for_the_text_it_is_in() {
    let missing = "no number has been printed in this text yet";
    assert!(error("say 3\nsay \"coin[s]\"").contains(missing));
    assert!(error("say \"[text of \"[3]\"] coin[s]\"").contains(missing));
    assert!(error("say \"coin[s for \"x\"]\"").contains("only a number can be agreed with"));
    // One printed on the way makes no difference
    assert_eq!(says("def aside {\n  say \"[1] aside[s]\"\n  \"\"\n}\nsay \"[3] [aside]coin[s]\""), "1 aside\n3 coins\n");
    assert_eq!(says("s is 5\nsay \"[(s)] coin[s]\""), "5 coins\n");
}

#[test]
fn a_noun_can_be_given_a_plural_before_or_after_it_is_a_class() {
    let class = "octopus is a subclass of item";
    let plural = "the plural of octopus is octopodes";
    for lines in [[class, plural], [plural, class]] {
        let source = format!("{}\nInky is an octopus\nsay \"[all instances of octopodes], [2] octopus[s]\"", lines.join("\n"));
        assert_eq!(says(&source), "Inky, 2 octopodes\n");
    }
    // One that isn't a class is still free to be something else
    assert_eq!(says("the plural of coin is coinage\ncoin is 2\nsay \"[coin] coin[s]\""), "2 coinage\n");
}

#[test]
fn a_pronoun_alone_is_about_whoever_was_named_last() {
    let source = format!("{CREW}when typing \"meet\", say \"[The Vox] meets [the Kim]. [They] and [Vox.they] nod.\"\nwhen taking the milk, say \"[They are] cold.\"\nwhen someone waits, say \"[They sigh].\"");
    assert_eq!(play(&source, 1, &["meet", "x vox", "take milk", "wait"]), [
        "Vox meets Kim. They and she nod.", "She looks tired. Her hat is red.", "It is cold.\nTaken.", "You sigh.\nTime passes.",
    ]);
    assert!(error("say \"[They] nod.\"").contains("nobody has been named yet"));
    assert!(error("The cat is an item\nthe cat's pronouns is \"zz\"\nsay \"[Cat.they]\"").contains("I don't know the pronouns zz"));
}

#[test]
fn a_verb_after_a_name_can_be_in_either_form() {
    // What can be read as code still is: the longer name, and a list
    let source = format!("{CREW}{USING}to use means using\nThe brass is an item in the den\nThe brass lamp is an item in the den\n\
        when typing \"all\" {{\n  for each who in [Vox, guards, player] {{\n\
            say \"[The who nod], [the who slowly open] a door[, and wave][, but don't] stop.\"\n\
            say \"[The who are] here, [the who have the lamp] and [the who use the lamp].\"\n  }}\n\
            say \"[The brass lamp] and [the brass lamp glow]. [The [Vox, Zed] listed].\"\n}}");
    assert_eq!(play(&source, 1, &["all"]), ["Vox nods, Vox slowly opens a door, and waves, but doesn't stop.\n\
        Vox is here, Vox has the lamp and Vox uses the lamp.\n\
        The guards nod, the guards slowly open a door, and wave, but don't stop.\n\
        The guards are here, the guards have the lamp and the guards use the lamp.\n\
        You nod, you slowly open a door, and wave, but don't stop.\n\
        You are here, you have the lamp and you use the lamp.\n\
        The brass lamp and the brass lamp glows. Vox and Zed."]);
}

#[test]
fn another_verb_goes_with_whoever_had_the_last() {
    let source = format!("{CREW}The lantern is an item in the den\nwhen typing \"all\" {{\n  for each who in [Vox, Kim, guards, player] {{\n    say \"[The who opens] [their] bag[, gets] [a lantern] from it[, and proffers] it to [the Zed].\"\n    say \"[Who.they bow] [and seldom smiles][, but doesn't] speak to [themself].\"\n  }}\n}}");
    assert_eq!(play(&source, 1, &["all"]), ["Vox opens her bag, gets a lantern from it, and proffers it to Zed.\n\
        She bows and seldom smiles, but doesn't speak to herself.\n\
        Kim opens their bag, gets a lantern from it, and proffers it to Zed.\n\
        They bow and seldom smile, but don't speak to themself.\n\
        The guards open their bag, get a lantern from it, and proffer it to Zed.\n\
        They bow and seldom smile, but don't speak to themselves.\n\
        You open your bag, get a lantern from it, and proffer it to Zed.\n\
        You bow and seldom smile, but don't speak to yourself."]);
    assert!(error("say \"You nod[, and smiles].\"").contains("nobody has had a verb yet"));
}

#[test]
fn verbs_can_be_joined_by_any_conjunction() {
    let source = format!("{CREW}def in conjunction: and\\/or = \"and/or\"\nwhen typing \"all\" {{\n  for each who in [Vox, player] {{\n    say \"[The who neither bows] [nor smiles][, yet waves][, then sits] [and then either sleeps] [or reads] [and/or hums].\"\n    say \"[one of][The who nods] [or blinks].[or]No.[stopping]\"\n  }}\n}}");
    assert_eq!(play(&source, 1, &["all"]), ["Vox neither bows nor smiles, yet waves, then sits and then either sleeps or reads and/or hums.\nVox nods or blinks.\n\
        You neither bow nor smile, yet wave, then sit and then either sleep or read and/or hum.\nNo."]);
}

#[test]
fn a_pronoun_can_come_before_the_name() {
    let source = format!("{CREW}when typing \"turn\", say \"[The Vox] waits. [about the Zed]As [they turn] round, [the Zed sees] [Vox.them].\"\nwhen typing \"look back\", say \"[about player][They wave].\"");
    assert_eq!(play(&source, 1, &["turn", "look back"]), ["Vox waits. As xe turns round, Zed sees her.", "You wave."]);
}

#[test]
fn the_player_can_use_any_pronoun() {
    assert_eq!(play(CREW, 1, &["x vox", "x her", "x him", "take milk", "drop them", "x guards", "x them", "x her"]), [
        "She looks tired. Her hat is red.", "She looks tired. Her hat is red.", "You can't see any such thing.", "Taken.", "Dropped.",
        "You see nothing special about the guards.", "You see nothing special about the guards.", "She looks tired. Her hat is red.",
    ]);
}

#[test]
fn things_can_have_an_article_of_their_own() {
    let source = "Some milk is an item in the box\nThe box is a container in the den\nThe sun is an item in the box\nthe sun's article is \"the\"\nThe scissors is an item in the box\nthe scissors's pronouns are plural\nThe hour is an item in the box";
    assert_eq!(play(source, 1, &["x box", "take some milk"]), ["In the box you can see some milk, the sun, some scissors, and an hour.", "Taken."]);
}

#[test]
fn a_description_is_of_what_was_just_made_whatever_its_article() {
    let source = "An umbrella is an item in the den\ndescription \"Wet.\"\nSome milk is an item in the den\ndescription \"White.\"\nA hat is an item\ndescription \"Tall.\"\nthe hat is in the den";
    assert_eq!(play(source, 1, &["x umbrella", "x milk", "x hat", "look"]), ["Wet.", "White.", "Tall.", "Den\nYou can see an umbrella, some milk, and a hat here."]);
}

#[test]
fn others_are_reported_in_the_same_words() {
    let source = "The guard is a person in the den\nThe box is a container in the den\nThe cup is an item in the den\nthe box is openable\n\
        when typing \"order\" {\n  guard.open box\n  guard.take cup\n  guard.inventory\n  guard.put cup in box\n  guard.close box\n}";
    assert_eq!(play(source, 1, &["order", "open box", "put box in box", "close box"]), [
        "The guard opens the box.\nThe guard takes the cup.\nThe guard is carrying a cup.\nThe guard puts the cup into the box.\nThe guard closes the box.",
        "You open the box, revealing a cup.", "You aren't carrying any such thing.", "You close the box.",
    ]);
}

#[test]
fn one_of_several_texts() {
    let said = |order: &str, times: usize| {
        let source = format!("when typing \"go\", say \"[one of]1[or]2[or]3[{order}]\"\n");
        play(&source.replace("\"go\"", "\"drip\""), 5, &vec!["drip"; times]).concat()
    };
    assert_eq!(said("stopping", 5), "12333");
    assert_eq!(said("cycling", 7), "1231231");
    let random = said("at random", 60);
    assert!(random.as_bytes().windows(2).all(|two| two[0] != two[1]) && ["1", "2", "3"].iter().all(|n| random.contains(n)), "{random}");
    let dealt = said("in random order", 30);
    assert!(dealt.as_bytes().chunks(3).all(|deal| [b'1', b'2', b'3'].iter().all(|n| deal.contains(n))), "{dealt}");
    let then = said("then at random", 40);
    assert!(then.starts_with("123") && then.as_bytes().windows(2).all(|two| two[0] != two[1]) && !then.starts_with("123123123123"), "{then}");
    let sticky = said("sticky random", 9);
    assert!(sticky.len() == 9 && sticky.chars().all(|c| sticky.starts_with(c)), "{sticky}");
    let any = said("purely at random", 60);
    assert!(any.len() == 60 && any.as_bytes().windows(2).any(|two| two[0] == two[1]), "{any}");
}

#[test]
fn each_one_of_remembers_for_itself() {
    let source = "The cup is an item in the den\nThe cup's description is \"[first time]New. [only][one of][The cup shines][or]Dull, [one of]yes[or]no[cycling][cycling].\"\n\
        when typing \"both\", say \"[one of]a[or]b[stopping][one of]a[or]b[stopping]\"";
    assert_eq!(play(source, 1, &["x cup", "x cup", "undo", "x cup", "x cup", "x cup", "both", "both"]), [
        "New. The cup shines.", "Dull, yes.", "Undone.", "Dull, yes.", "The cup shines.", "Dull, no.", "Aa", "Bb",
    ]);
}

#[test]
fn changing_a_list_changes_only_that_one() {
    // The second has the same list until one of them changes
    assert_eq!(says("L is [1, 2, 3]\nL is [1, 2, 3]\nM is L\nadd 4 to L\nput 0 at the front of L\nremove 2 from L\nremove 9 from L\nsay draw from L\nsay L\nsay M").as_str(), "0\n1, 3, and 4\n1, 2, and 3\n");
    // One being gone through stays as it was
    assert_eq!(says("L is [1, 2]\nfor each n in L, add n + 2 to L\nsay L"), "1, 2, 3, and 4\n");
    // A list a thing has from its kind, or doesn't have yet
    let source = "bag is a subclass of item\nbag's marks is [1]\nThe sack is a bag\nThe purse is a bag\nadd 2 to the sack's marks\nadd 3 to the sack's marks\nadd 5 to the sack's notes\nnotes is a property\nsay sack's marks\nsay purse's marks\nsay sack's notes";
    assert_eq!(says(source), "1, 2, and 3\n1\n5\n");
    // One made by let, and one that isn't a list
    assert_eq!(says("compile {\n  let l be []\n  for each n in 1 to 3, put n at the front of l\n  say l\n}"), "3, 2, and 1\n");
    assert!(error("gold is 5\nadd 1 to gold").contains("needs a list and was given a number"));
}

#[test]
fn a_change_to_a_list_is_noticed_and_undone() {
    let source = "The cup is an item in the den\nthe cup's marks is [1]\nwhen the cup's marks contains 3, say \"no\"\n".replace("when the cup's marks contains 3, say \"no\"\n", "def (x) is full = count of x's marks > 2\nwhen the cup becomes full, say \"Full.\"\n")
        + "L is a list\nwhen typing \"mark\" {\n  add 7 to the cup's marks\n  add 7 to L\n  say count of L\n}";
    assert_eq!(play(&source, 1, &["mark", "mark", "undo", "mark"]), ["1", "Full.\n2", "Undone.", "Full.\n2"]);
}

#[test]
fn each_of_takes_all_that_follows() {
    assert_eq!(says("M is a list\nM is each of [1, 2] as x, x + 1\nsay M\nsay each of [1, 2] as x, x * 10 + 1"), "2 and 3\n11 and 21\n");
}

#[test]
fn asking_about_text_doesnt_use_it_up() {
    // Asked once as play begins, and again at every change
    let source = "The cup is an item in the den\nthe cup's weight is 1\nthe cup's mood is \"[one of]1[or]2[or]3[at random][one of]a[or]b[stopping]\"\n\
        when the cup's mood becomes \"zz\", say \"Never.\"\nwhen typing \"mood\" {\n  say cup's mood\n  the cup's weight += 1\n}";
    let said = play(source, 1, &["mood", "mood"]);
    assert!(said[0].ends_with('a') && said[1].ends_with('b'), "{said:?}");
}

#[test]
fn text_on_its_own_is_a_mistake() {
    let message = error("when typing \"wave\" {\n  \"You wave.\"\n}");
    assert!(message.starts_with("test.cas:3:") && message.contains("never printed"), "{message}");
    assert_eq!(says("def greeting = \"Hi.\"\nsay greeting"), "Hi.\n");
}

#[test]
fn a_mistyped_action_is_found_before_play() {
    assert!(error("when typing \"x\", player.tkae player").contains("tkae"));
}

#[test]
fn a_control_word_can_be_made_in_the_language() {
    let source = "n is a number\ndef repeat (body: tail) until (test: closure question) {\n  body\n  while not test, body\n}\nrepeat {n += 1} until n > 3\nsay n";
    assert_eq!(says(source), "4\n");
}

#[test]
fn a_hole_hides_a_global_only_where_it_is_in_force() {
    // The author's `test` goes into `unless`, which has a hole called test
    let source = "test is a number\ntest is 7\nunless false, say test";
    assert_eq!(says(source), "7\n");
}

#[test]
fn definitions_and_names_can_come_after_their_use() {
    assert_eq!(says("shout \"hi\"\ndef shout (words) = say \"[words]!\""), "Hi!\n");
    assert_eq!(says("the lamp is in the den\nif lamp is in den, say \"yes\"\nThe den is a room\nThe lamp is an item"), "yes\n");
}

#[test]
fn nothing_cares_about_case_but_quotes() {
    assert_eq!(says("SAY \"Hello THERE\""), "Hello THERE\n");
}

#[test]
fn a_backslash_makes_punctuation_in_a_quote_only_itself() {
    assert_eq!(says(r#"say "\[north\] \"Hi.\" C:\\""#), "[north] \"Hi.\" C:\\\n");
    // Even if what is in the brackets would be code
    assert_eq!(says("gold is 5\nsay \"\\[gold] \\\\[gold] [gold]\""), "[gold] \\5 5\n");
    // Before anything else it is only a backslash
    assert_eq!(says(r#"say "a\b \ c""#), "a\\b \\ c\n");
    // It is found where a statement, a test and a block end
    assert_eq!(says("if true {\n  say \"\\\"}\"\n  say \"[uppercase \"\\\"\\[a\"]\"\n}"), "\"}\n\"[A\n");
    let source = "def reply to (x) = \"No.\"\ndef reply to (x) when x = \"a \\\" = b\" = \"Yes.\"\nsay reply to \"a \\\" = b\"";
    assert_eq!(says(source), "Yes.\n");
    assert_eq!(says("x is \"a\"\nif \"\\\"\" is not x, say \"Not.\""), "Not.\n");
    assert_eq!(says("x is \"\\[a]\"\nif x is \"\\[a\\]\", say \"Same.\""), "Same.\n");
}

#[test]
fn quotes_and_brackets_go_inside_each_other() {
    // The brace in a quote, after a list, isn't the end of the block
    assert_eq!(says("if true {\n  say \"[[\"a\", \"b\"] joined by \"}\"]\"\n  say \"after\"\n}"), "A}b\nafter\n");
    assert_eq!(says("if true {\n  say \"<[\"([\"}\"])\"]>\" // }\n  say \"after\"\n}"), "<(})>\nafter\n");
    assert_eq!(says("say \"[[\"a\", \"b\"] joined by \"\n\"]\""), "A\nb\n");
}

#[test]
fn new_punctuation_can_be_defined() {
    let source = "def in delimited: <<(text: raw except <>)>>\ndef <<(text: raw except <>)>> = @concat-text(\"*\", text, \"*\")\nsay <<one, two { three>>";
    assert_eq!(says(source), "*one, two { three*\n");
}

#[test]
fn a_guard_can_have_in_it_what_its_pattern_matches() {
    // Reading the 2 tries the pattern, which needs the guard
    let source = "def in even: (n: digits) provided @parse-number(n) mod 2 is 0 = n\ndef (x: even) ok = say \"Even.\"\n4 ok";
    assert_eq!(says(source), "Even.\n");
    // The same by way of a routine
    let source = "def in even: (n: digits) provided is-even of n = n\ndef is-even of (n) = @parse-number(n) mod 2 is 0\ndef (x: even) ok = say \"Even.\"\n4 ok";
    assert_eq!(says(source), "Even.\n");
    let source = "def in even: (n: digits) provided @parse-number(n) mod 2 is 0 = n\ndef (x: even) ok = say \"Even.\"\nwhen typing \"count [n: even]\", say \"[n] it is.\"";
    assert_eq!(play(source, 1, &["count 6"]), ["6 it is."]);
    // A mistake in one is still told
    let message = error("def in even: (n: digits) provided glorp 2 = n\ndef (x: even) ok = say \"Even.\"\n4 ok");
    assert!(message.contains("glorp"), "{message}");
}

#[test]
fn a_def_in_a_group_can_be_only_a_pattern() {
    let source = "def in please: please/kindly // = not this\ndef in please: if you would\ndef in braced: {(inside: many please)}  \ndef (x: please) wave = say \"[@type(x)]\"\ndef (x: braced) nod = say \"Nod.\"\nkindly wave\nif you would wave\n{please} nod";
    assert_eq!(says(source), "Nothing\nNothing\nNod.\n");
    // With a guard, and replacing one
    let source = "def in even: (n: digits) provided @parse-number(n) mod 2 is 0\ndef (x: even) ok = say \"Even.\"\ndef (n: digits) ok = say \"Odd.\"\n4 ok\n3 ok\ndef in w: a\nreplace def in w: a = \"b\"\ndef show (x: w) = say x\nshow a";
    assert_eq!(says(source), "Even.\nOdd.\nb\n");
    for source in ["def wave", "def in command: wave", "def in root: #status", "def at call: wave (x)","def in please:"] {
        let message = error(source);
        assert!(message.contains("needs = and what it means"), "{source}: {message}");
    }
}

#[test]
fn a_clash_names_both_places() {
    let message = error("def wave = say \"a\"\ndef wave = say \"b\"");
    assert!(message.contains("test.cas:3") && message.contains("test.cas:2") && message.contains("replace def"), "{message}");
    assert_eq!(says("def wave = say \"a\"\nreplace def wave = say \"b\"\nwave"), "B\n".to_lowercase());
}

#[test]
fn what_is_replaced_has_to_be_there() {
    let missing = |source: &str, what: &str| {
        let message = error(source);
        assert!(message.contains(&format!("there is no \"{what}\" to replace")), "{message}");
    };
    missing("replace def wave = say \"a\"", "wave");
    missing("def wave = say \"a\"\nreplace def wav = say \"b\"", "wav");
    missing("replace def in command: wave = say \"a\"", "wave");
    let sizes = "def size of (n) = \"small\"\ndef size of (n) when n > 5 = \"big\"\n";
    missing(&format!("{sizes}replace def size of (n) when n > 9 = \"huge\""), "size of (n) when n > 9");
    missing("def size of (n) = \"small\"\nreplace def size of (n) when n > 9 = \"huge\"", "size of (n) when n > 9");
    assert_eq!(says(&format!("{sizes}replace def size of (n) when n > 5 = \"huge\"\nsay size of 6\nsay size of 5")), "huge\nsmall\n");
}

#[test]
fn a_tie_is_an_error_with_both_readings() {
    let message = error("n is a number\nif n is 0, if n is 1, say \"x\" else say \"y\"");
    assert!(message.contains("could mean more than one thing"), "{message}");
}

#[test]
fn mistakes_say_where_they_are() {
    let message = error("say \"fine\"\nsay lampp");
    assert!(message.starts_with("test.cas:3:") && message.contains("lampp"), "{message}");
    // One in a body nothing has called yet
    let message = error("def wave {\n  say \"a\"\n  sya \"b\"\n}");
    assert!(message.starts_with("test.cas:4:"), "{message}");
}

#[test]
fn a_property_routine_knows_what_it_belongs_to() {
    let source = "sack is a subclass of container\nsack's size is 3\nsack's room left is {its size - count of its things}\nsack's things is {contents of it}\nThe red sack is a sack\nThe blue sack is a sack\nblue sack's size is 9\nThe pea is an item in the blue sack\nsay red sack's room left\nsay blue sack's room left";
    assert_eq!(says(source), "3\n8\n");
}

#[test]
fn a_quote_from_a_property_routine_is_about_its_owner() {
    let source = "dog is a subclass of item\ndog's noise is \"woof\"\ndog's greeting is {\"[it] says [its noise]\"}\ndog's pal is nothing\ndog's intro is {\n  let me be it\n  \"[me] and [its pal's greeting], [its noise]\"\n}\nRex is a dog\nRex's noise is \"arf\"\nFido is a dog\nRex's pal is Fido\nThe stone is an item\nsay Rex's greeting\nsay Rex's intro";
    assert_eq!(says(source), "Rex says arf\nRex and Fido says woof, arf\n");
}

#[test]
fn a_value_can_be_asked_its_type() {
    let source = "The lamp is an item\nn is a number\nv is a variable\nsay type of n\nsay type of \"a\"\nsay type of text of \"a\"\nsay type of lamp\nsay type of {n}\nsay type of v\nsay type of empty list";
    assert_eq!(says(source), "number\ntemplate\ntext\nobject\nclosure\nnothing\nlist\n");
    let source = "The lamp is an item\nn is a number\nif n is a number, say 1\nif n is not a text, say 2\nif \"a\" is a text, say 3\nif lamp is an object and lamp is an item, say 4\nif {n} is a closure, say 5\nif lamp is a number, say 6\nn is \"five\"\nif n is a text, say 7\ndone is a bool\nif done is a bool and not done, say 8\nsay type of (not done)";
    assert_eq!(says(source), "1\n2\n3\n4\n5\n7\n8\nbool\n");
}

#[test]
fn where_picks_from_a_list_by_it() {
    let source = "The apple is an item in the den\nthe apple is edible\nThe fence is an item in the den\ndef scope snacks = everything in player's location where it is edible\nwhen typing \"nibble [snack: snacks]\", say \"You nibble [the snack].\"";
    assert_eq!(play(source, 1, &["nibble apple", "nibble fence"]), ["You nibble the apple.", "You can't see any such thing."]);
    assert_eq!(says("say count of (@list(1, 5, 9) where it > 3)\nsay @list(1, 5, 9) where it > 3 and it < 9"), "2\n5\n");
}

#[test]
fn a_guard_decides_whether_a_pattern_fits() {
    let source = "The brass key is an item in the den\nThe iron key is an item in the den\nthe iron key is edible\ndef in amount: (n: digits) = @parse-number(n)\ndef in size: (n: amount) provided n mod 2 is 0 = \"even\"\ndef in size: (n: amount) provided n mod 2 is not 0 = \"odd\"\ndef in small: (n: amount) provided n < 10 = n\ndef in snack: (thing: visible) provided thing is edible = thing\nwhen typing \"judge [s: size]\", say s\nwhen typing \"count [n: small]\", say n + 1\nwhen typing \"nibble [x: snack]\", say \"You nibble [the x].\"";
    let answers = play(source, 1, &["judge 6", "judge 7", "count 9", "count 10", "nibble key", "nibble brass"]);
    assert_eq!(answers, ["even", "odd", "10", "I don't understand that sentence.", "You nibble the iron key.", "I don't understand that sentence."]);
}

#[test]
fn numbers_can_be_typed_in_digits_or_words() {
    let source = "def in even: (n: number) provided n mod 2 is 0 = n\nwhen typing \"split [n: even]\", say n / 2\nwhen typing \"split [n: number]\", say \"Odd.\"\nwhen typing \"say [n: number]\", say n";
    let cases = [
        ("say 42", "42"), ("say -7", "-7"), ("say zero", "0"), ("say six", "6"), ("say sixteen", "16"), ("say sixty", "60"),
        ("say Twenty-One", "21"), ("say twenty one", "21"), ("say a hundred", "100"), ("say one hundred and five", "105"),
        ("say nine hundred ninety-nine thousand nine hundred and ninety nine", "999999"), ("say a thousand and one", "1001"),
        ("say two thousand three hundred", "2300"), ("split six", "3"), ("split seven", "Odd."),
        ("say sixish", "I don't understand that sentence."), ("say twenty eleven", "I don't understand that sentence."),
    ];
    let lines: Vec<&str> = cases.iter().map(|(line, _)| *line).collect();
    let wanted: Vec<&str> = cases.iter().map(|(_, answer)| *answer).collect();
    assert_eq!(play(source, 1, &lines), wanted);
}

#[test]
fn a_general_command_answers_what_a_guarded_one_refuses() {
    let source = "The apple is an item in the den\nthe apple is edible\nThe fence is an item in the den\ndef in amount: (n: digits) = @parse-number(n)\ndef in even: (n: amount) provided n mod 2 is 0 = n\ndef in snack: (x: visible) provided x is edible = x\nwhen typing \"split [n: amount]\", say \"That's not even.\"\nwhen typing \"split [n: even]\", say n / 2\nwhen typing \"nibble [x: snack]\", say \"Yum.\"\nwhen typing \"nibble [x: visible]\", say \"[the x] would break your teeth.\"";
    let answers = play(source, 1, &["split 6", "split 7", "split hairs", "nibble apple", "nibble fence", "nibble moon"]);
    assert_eq!(answers, ["3", "That's not even.", "I don't understand that sentence.", "Yum.", "The fence would break your teeth.", "You can't see any such thing."]);
}

#[test]
fn a_guard_in_source_tests_only_what_cannot_change() {
    let defs = "def in even: (n: phrase) provided n mod 2 is 0 = n\ndef at statement: halve (n: even) = n / 2\ngold is a number\ngold is 4\n";
    assert_eq!(says(&format!("{defs}say (halve 6)\nsay (halve 2 + 2)")), "3\n2\n");
    assert!(error(&format!("{defs}halve 7")).starts_with("test.cas:6:"));
    let message = error(&format!("{defs}halve gold"));
    assert!(message.contains("already known"), "{message}");
}

#[test]
fn names_take_articles_unless_they_are_proper() {
    let source = "The lamp is an item\nAn umbrella is an item\nBob is a person\nsay \"[the lamp], [an umbrella], [the Bob].\"\nsay \"Here is [the lamp]. [the lamp] shines.\"";
    assert_eq!(says(source), "The lamp, an umbrella, Bob.\nHere is the lamp. The lamp shines.\n");
}

#[test]
fn a_rule_adds_unless_it_is_instead() {
    let source = "The coal is an item in the den\nThe ember is an item in the den\nwhen taking the coal, say \"Mucky!\" instead\nwhen taking the ember {\n  say \"Hot!\"\n}";
    let answers = play(source, 1, &["take coal", "take ember", "i"]);
    assert_eq!(answers, ["Mucky!", "Hot!\nTaken.", "You are carrying an ember."]);
}

#[test]
fn instead_works_at_every_stage() {
    // Said instead, but still done
    let source = "when the player has taken the crown, say \"Heavy!\" instead\nafter taking the lamp {\n  say \"Bright!\"\n} instead\nwhen the player has taken a treasure, say \"treasure\"\nwhen the player has taken the cup, say \"Cup.\"";
    assert_eq!(guarded(source, &["take crown", "take lamp", "take cup", "i"]), ["Heavy!", "Bright!", "Taken.\nCup.", "You are carrying a cup, a lamp, and a crown."]);
    // Even what is fixed can be taken if a rule is instead of the checks
    let source = "the cup is fixed\nwhen trying to take the cup, say \"Heave!\" instead";
    assert_eq!(guarded(source, &["take cup"]), ["Heave!\nTaken."]);
    let source = "when trying to take something, refuse \"No.\"\nwhen failing to take something, say \"fail\"\nwhen failing to take the cup, say \"Bah!\" instead\nwhen failing to take the crown, say \"Tch.\"";
    assert_eq!(guarded(source, &["take lamp", "take cup", "take crown"]), ["No.\nfail", "No.\nBah!", "No.\nfail\nTch."]);
    let source = "when every turn, say \"tick\"\nwhen every turn and the lamp is lit, say \"hiss\" instead\nwhen typing \"light\", the lamp is lit";
    assert_eq!(guarded(source, &["wait", "light"]), ["Time passes.\ntick", "hiss"]);
}

#[test]
fn only_what_is_less_close_is_replaced() {
    let source = "when taking the crown, say \"crown\"\nwhen taking a treasure, say \"treasure\" instead\nwhen taking an item, say \"item\"";
    assert_eq!(guarded(source, &["take crown", "take cup"]), ["crown\ntreasure", "item\nTaken."]);
    // Another action done by the one that is instead still reports
    let source = "when taking the crown {\n  the guard takes the cup\n  say \"crown\"\n} instead";
    assert_eq!(guarded(source, &["take crown"]), ["The guard takes the cup.\ncrown"]);
}

#[test]
fn after_is_only_about_what_was_just_done() {
    let source = "after taking the lamp and the player has taken the crown, say \"both\"";
    assert_eq!(guarded(source, &["take lamp", "take crown", "drop lamp", "take lamp"]), ["Taken.", "Taken.", "Dropped.", "Taken.\nboth"]);
}

#[test]
fn the_closest_kind_wins_whatever_the_order() {
    let source = "treasure is a subclass of item\ncrown is a subclass of treasure\nThe gold crown is a crown in the den\nThe ring is a treasure in the den\nThe stick is an item in the den\nwhen taking the gold crown, say \"gold crown\"\nwhen taking a crown, say \"old crown\"\nwhen taking a crown, say \"new crown\"\nwhen taking a treasure, say \"treasure\"\nwhen taking an item, say \"item\"\nwhen taking, say \"anything\"";
    let answers = play(source, 1, &["take gold crown", "take ring", "take stick"]);
    assert_eq!(answers, ["gold crown\nnew crown\nold crown\ntreasure\nitem\nanything\nTaken.", "treasure\nitem\nanything\nTaken.", "item\nanything\nTaken."]);
}

#[test]
fn a_rule_can_have_a_second_noun_and_a_condition() {
    let source = "The coal is an item in the den\nThe cup is an item in the den\nThe box is a container in the den\nThe sack is a container in the den\nThe safe is a container in the den\nhot is an adjective\nwhen putting an item in the box, say \"box\" instead\nwhen putting the coal in a container, say \"coal in container\" instead\nwhen putting the coal in the box, say \"coal in box\" instead\nwhen putting an item in a container and the coal is hot, say \"too hot\" instead\nwhen dropping and the coal is hot, say \"hot drop\"\nwhen typing \"heat\", the coal is hot";
    let answers = play(source, 1, &[
        "take coal", "take cup", "put coal in box", "put coal in sack", "put cup in box", "put cup in sack", "take cup", "heat",
        "put cup in sack", "put cup in box", "drop cup",
    ]);
    assert_eq!(answers[2..], [
        "coal in box", "coal in container", "box", "You put the cup into the sack.", "Taken.", "", "too hot", "too hot", "hot drop\nDropped.",
    ]);
}

#[test]
fn which_rules_run_is_settled_before_any_do() {
    let source = "The coal is an item in the den\nhot is an adjective\nwhen taking an item and coal is not hot, say \"cool\"\nwhen taking the coal {\n  say \"It flares up.\"\n  coal is hot\n}\nbefore waiting and coal is hot, say \"It glows.\"\nwhen every turn and coal is hot, say \"Tick.\"";
    assert_eq!(play(source, 1, &["wait", "take coal", "wait"]), ["Time passes.", "It flares up.\ncool\nTaken.\nTick.", "It glows.\nTime passes.\nTick."]);
}

const GUARD: &str = "The guard is a person in the den\nThe lamp is an item in the den\nThe cup is an item in the den\nlit is an adjective\nasleep is an adjective\ntreasure is a subclass of item\nThe crown is a treasure in the den\n";

/// Play with a guard, a lamp, a cup and a crown.
fn guarded(source: &str, lines: &[&str]) -> Vec<String> {
    play(&format!("{GUARD}{source}"), 1, lines)
}

#[test]
fn a_predicate_tells_as_a_statement_and_asks_in_a_condition() {
    let source = "when typing \"order\", the guard takes the lamp\nwhen typing \"stow [x: held]\", the player puts x on the shelf\nThe shelf is a supporter in the den\nafter someone takes something {\n  if the guard is taking the lamp, say 1\n  if the guard takes a treasure, say 2\n  if the guard takes the crown, say 6\n  if taking something, say 3\n  if the guard is not taking the cup, say 4\n  if not taking the cup, say 5\n}\nwhen typing \"idle\" {\n  if taking, say \"busy\" else say \"idle\"\n}";
    assert_eq!(guarded(source, &["order", "take cup", "stow cup", "idle"]), [
        "The guard takes the lamp.\n1\n4\n5", "Taken.\n3\n4", "You put the cup on the shelf.", "idle",
    ]);
}

#[test]
fn a_rule_with_no_subject_is_about_the_player() {
    let source = "when typing \"order\", the guard takes the lamp\nwhen someone takes the lamp, say \"someone\"\nwhen taking the lamp, say \"you\"\nwhen someone other than the player takes something, say \"not you\"";
    assert_eq!(guarded(source, &["order", "drop lamp", "take lamp"])[0], "not you\nsomeone\nThe guard takes the lamp.");
    assert_eq!(guarded(source, &["take lamp"]), ["you\nsomeone\nTaken."]);
}

#[test]
fn a_description_can_call_what_it_finds_something() {
    let source = "when typing \"order\", the guard takes the crown\nwhen someone (called thief) takes a treasure (called prize) and thief is not player, say \"[the thief] grabs [the prize]!\" instead\nwhen typing \"check\" {\n  if someone asleep (called sleeper) exists, say \"[the sleeper] snores.\" else say \"All awake.\"\n}\nwhen typing \"drug\", the guard is asleep";
    assert_eq!(guarded(source, &["check", "order", "drug", "check"]), ["All awake.", "The guard grabs the crown!", "", "The guard snores."]);
    // Neither side of an or can promise to have found anything
    let message = error(&format!("{ROOM}{GUARD}if someone (called x) is asleep or lamp is lit, say x"));
    assert!(message.contains("can't read this from \"x\""), "{message}");
}

#[test]
fn what_a_rule_calls_things_is_safe_from_other_rules() {
    let source = "The maid is a person in the den\nwhen typing \"order\", the guard takes the lamp\nwhen someone (called who) takes the lamp and who is not player {\n  the maid takes the cup\n  say \"[the who], lamp\"\n} instead\nwhen someone (called who) takes the cup, say \"[the who], cup\" instead";
    assert_eq!(guarded(source, &["order"]), ["The maid, cup\nThe guard, lamp"]);
}

#[test]
fn telling_needs_a_thing_and_random_makes_one() {
    let source = "when typing \"order\", someone random in the player's location other than the player takes a random treasure\nwhen typing \"clear\", remove the guard from play";
    let answers = guarded(source, &["order", "clear", "order"]);
    assert_eq!(answers[0], "The guard takes the crown.");
    assert!(answers[2].contains("there is nothing here that fits"), "{}", answers[2]);
    assert!(error(&format!("{ROOM}{GUARD}someone takes the lamp")).contains("needs a particular one"));
    assert!(error(&format!("{ROOM}{GUARD}the guard takes a treasure")).contains("needs a particular one"));
}

#[test]
fn a_condition_that_implies_another_is_closer() {
    // Through a definition, and in whatever order it is written
    let source = "def (x) is precious = x is a treasure and x is lit\nwhen taking something and the noun is precious, say \"precious\" instead\nwhen the noun is a treasure and taking, say \"treasure\" instead\nwhen typing \"polish\", the crown is lit";
    assert_eq!(guarded(source, &["take crown"]), ["treasure"]);
    assert_eq!(guarded(source, &["polish", "take crown"])[1], "precious");
    // Neither implies the other, so the newest
    let source = "when taking the crown, say \"crown\" instead\nwhen taking an item and lamp is lit, say \"by lamplight\" instead\nwhen typing \"light\", the lamp is lit";
    assert_eq!(guarded(source, &["take crown"]), ["crown"]);
    assert_eq!(guarded(source, &["light", "take crown"])[1], "by lamplight");
}

#[test]
fn or_puts_a_rule_with_both_actions() {
    let source = "when taking the lamp or dropping the lamp, say \"Careful!\"";
    assert_eq!(guarded(source, &["take lamp", "drop lamp", "take cup"]), ["Careful!\nTaken.", "Careful!\nDropped.", "Taken."]);
}

#[test]
fn a_rule_needs_a_moment_that_can_come() {
    let rule = |when: &str| error(&format!("{ROOM}{GUARD}when {when}, say 1"));
    assert!(rule("the lamp is lit").contains("say becomes"));
    assert!(rule("taking the lamp and lamp is lit or cup is lit").contains("say becomes"));
    assert!(rule("taking the lamp and dropping the lamp").contains("never be true"));
}

#[test]
fn becoming_runs_each_time_straight_after_the_change() {
    let source = "when the lamp becomes lit, say \"on\"\nwhen the lamp becomes not lit, say \"off\"\nwhen typing \"flicker\" {\n  the lamp is lit\n  say \"-\"\n  the lamp is lit\n  the lamp is not lit\n  the lamp is lit\n}";
    assert_eq!(guarded(source, &["flicker", "undo", "flicker"]), ["on\n-\noff\non", "Undone.", "on\n-\noff\non"]);
}

#[test]
fn becoming_sees_changes_nobody_made_directly() {
    let source = "The cave is a room\nThe cave is north of the den\ndef (x) is bright = x is location of lamp and lamp is lit\nthe lamp is lit\nwhen the cave becomes bright and the player is in the cave, say \"Bats scatter.\"\nwhen the den becomes bright, say \"Home is bright.\"";
    let answers = guarded(source, &["take lamp", "n", "drop lamp", "take lamp", "s", "drop lamp"]);
    assert_eq!([&answers[0], &answers[2], &answers[5]], ["Taken.", "Bats scatter.\nDropped.", "Home is bright.\nDropped."]);
}

#[test]
fn something_becoming_is_asked_of_each_thing() {
    let source = "the cup is lit\nwhen something (called x) becomes lit, say \"[the x] glows.\"\nwhen typing \"rub [thing: visible]\", thing is lit\nwhen typing \"make\" {\n  spare is a new treasure\n  spare is lit\n}\nspare is a variable";
    assert_eq!(guarded(source, &["rub cup", "rub lamp", "rub crown", "rub lamp", "make"]), ["", "The lamp glows.", "The crown glows.", "", "The treasure glows."]);
}

#[test]
fn a_change_undone_at_once_still_happened() {
    let source = "when the lamp becomes lit, the lamp is not lit\nwhen the lamp becomes not lit, say \"off\"\nwhen something (called x) becomes lit, say \"[the x]\"\nwhen something (called x) becomes not lit, say \"not [the x]\"\nwhen typing \"light\", the lamp is lit";
    assert_eq!(guarded(source, &["light", "light"]), ["off\nnot the lamp\nThe lamp", "off\nnot the lamp\nThe lamp"]);
}

#[test]
fn setting_up_is_not_becoming() {
    let source = "when the lamp becomes lit, say \"on\"\nwhen the cup becomes lit, say \"cup\"\nthe lamp is lit\ndef initialize (x) when x is the cup = x is lit";
    let source = format!("{ROOM}{GUARD}{source}");
    let opening = with_stack(move || Game::start(compile(&source).unwrap_or_else(|e| panic!("{e}")).0, 1, "unused.sav".into()).1);
    assert!(!opening.contains("on\n") && !opening.contains("cup\n"), "{opening}");
}

#[test]
fn a_loop_of_becoming_is_an_error_like_any_other() {
    let source = "when the lamp becomes lit, the lamp is not lit\nwhen the lamp becomes not lit, the lamp is lit\nwhen typing \"light\", the lamp is lit";
    assert!(guarded(source, &["light"])[0].contains("too deep"));
}

#[test]
fn an_action_can_be_met_at_every_stage() {
    let source = "the cup is fixed\nwhen trying to take something, say \"try\"\nwhen taking the lamp, say \"do\"\nwhen the player has taken something (called x), say \"has [the x]\"\nwhen failing to take something, say \"fail\"\nwhen someone fails to take the crown, say \"[the actor] can't\"\nwhen trying to take the crown, refuse \"No.\"\nwhen someone other than player tries to take the crown, refuse \"Not you.\"\nwhen typing \"order\", the guard takes the crown";
    assert_eq!(guarded(source, &["take lamp", "take cup", "take crown", "order"]), [
        "try\ndo\nTaken.\nhas the lamp", "try\nThat's fixed in place.\nfail", "No.\nfail\nYou can't", "Not you.\nThe guard can't",
    ]);
}

#[test]
fn a_refusal_holds_whatever_a_story_says_of_the_doing() {
    let source = "the cup is fixed\nwhen taking the cup, say \"Mine!\" instead\nafter taking the cup, say \"after\"\nThe letter is an item in the den\nwhen opening the letter, say \"You slit it open.\" instead";
    assert_eq!(guarded(source, &["take cup", "open letter", "open lamp"]), ["That's fixed in place.", "You slit it open.", "That's not something you can open."]);
}

#[test]
fn has_is_a_moment_alone_and_the_past_beside_one() {
    let source = "when the player has taken the lamp and the player has taken the cup, say \"both\"\nwhen dropping something and the player has taken the crown, say \"crowned\"\nwhen the player has dropped the cup or the player has dropped the lamp, say \"clatter\"";
    assert_eq!(guarded(source, &["take lamp", "drop lamp", "take cup", "take crown", "drop cup", "take cup"]), [
        "Taken.", "Dropped.\nclatter", "Taken.\nboth", "Taken.", "crowned\nDropped.\nclatter", "Taken.\nboth",
    ]);
}

#[test]
fn was_is_this_turn_and_has_is_ever() {
    let source = "the cup is fixed\nwhen typing \"check\" {\n  if the player has taken the lamp, say 1\n  if the player has not taken the lamp, say 2\n  if the player was taking the lamp, say 3\n  if the player was taking the lamp in the last 3 turns, say 4\n  if the player was trying to take the cup in the last 2 turns, say 5\n  if the player has taken the cup, say 6\n}\neach turn unless the player was waiting, say \"tick\"\neach turn if the player was trying to take the cup, say \"tock\"";
    assert_eq!(guarded(source, &["check", "take lamp", "check", "wait", "take cup", "check", "check"]), [
        "2\ntick", "Taken.\ntick", "1\n4\ntick", "Time passes.", "That's fixed in place.\ntick\ntock", "1\n5\ntick", "1\ntick",
    ]);
    // Blocked from waiting, so didn't wait
    let source = "when trying to wait, refuse \"No time!\"\neach turn unless the player was waiting, say \"tick\"\neach turn if the player was trying to wait, say \"tried\"";
    assert_eq!(guarded(source, &["wait"]), ["No time!\ntick\ntried"]);
}

#[test]
fn what_was_so_is_remembered() {
    let source = "The cave is a room\nThe cave is north of the den\nwhen typing \"flash\" {\n  the lamp is lit\n  the lamp is not lit\n}\nwhen typing \"check\" {\n  if the lamp was lit in the last 2 turns, say 1\n  if the lamp has been lit, say 2\n  if the player was ever in the cave, say 3\n  if something (called x) has been lit, say \"[the x]\"\n}\neach turn {\n  if the lamp was lit, say \"flash!\"\n}\nwhen typing \"ask [x: visible]\" {\n  if x has been lit, say \"yes\" else say \"no\"\n}";
    assert_eq!(guarded(source, &["check", "flash", "check", "check", "n", "s", "check", "ask lamp", "ask cup", "undo", "undo", "undo", "undo", "undo", "undo", "undo", "undo", "check"]), [
        "", "flash!", "1\n2\nThe lamp", "2\nThe lamp", "Cave", "Den\nYou can see a guard, a lamp, a cup, and a crown here.", "2\n3\nThe lamp", "yes", "no",
        "Undone.", "Undone.", "Undone.", "Undone.", "Undone.", "Undone.", "Undone.", "Undone.", "",
    ]);
    let message = error(&format!("{ROOM}{GUARD}when typing \"near [x: visible]\" {{\n  if the lamp was in x, say 1\n}}"));
    assert!(message.contains("depends on \"x\""), "{message}");
}

#[test]
fn a_verb_can_be_given_its_past() {
    let source = "shrining is an action of person\n\"shrove\" is the past of shrining\nwhen shrining, say \"ok\"\nwhen typing \"shrine\", player.shrine\nwhen the player has shrove, say \"done\"";
    assert_eq!(guarded(source, &["shrine"]), ["ok\ndone"]);
}

#[test]
fn before_and_after_surround_and_stop_stops() {
    let source = "The coal is an item in the den\nThe cup is an item in the den\nbefore taking, say \"You reach out.\"\nafter taking, say \"Good.\"\nbefore taking the coal {\n  say \"No.\"\n  stop\n}";
    assert_eq!(play(source, 1, &["take cup", "take coal"]), ["You reach out.\nTaken.\nGood.", "No."]);
}

#[test]
fn a_command_pattern_gives_its_holes_to_its_body() {
    let source = "The cup is an item in the den\nwhen typing \"praise [thing: visible] as [words: rest]\", say \"[the thing] is [words].\"";
    // rest stops at the end of the line, which for a command is its end
    assert_eq!(play(source, 1, &["praise the cup as very fine"]), ["The cup is very fine."]);
}

#[test]
fn misreadings_are_told_apart() {
    let source = "The brass key is an item in the den\nThe iron key is an item in the den";
    let answers = play(source, 1, &["", "frobnicate", "take", "take moon", "take brass key quickly", "drop key", "take key", "iron", "i"]);
    assert_eq!(answers, [
        "I beg your pardon?",
        "That's not a verb I recognise.",
        "You'll have to say what you want to take.",
        "You can't see any such thing, unless you already have it.",
        "I don't understand that sentence.",
        "You aren't carrying any such thing.",
        "Which do you mean, the brass key or the iron key?",
        "Taken.",
        "You are carrying an iron key.",
    ]);
}

#[test]
fn a_thing_named_in_full_needs_no_question() {
    let source = "The key is an item in the den\nThe key ring is an item in the den";
    assert_eq!(play(source, 1, &["take key", "i"])[1], "You are carrying a key.");
}

#[test]
fn nothing_typed_is_code() {
    let source = "The cup is an item in the den\nwhen typing \"echo [words: rest]\", say \"<[words]>\"";
    let answers = play(source, 1, &["say \"hi\"", "player.win", "the cup is in player", "echo \" player.win #command-end [cup]", "#play-start", "i"]);
    assert_eq!(answers[0], "That's not a verb I recognise.");
    assert_eq!(answers[1], "That's not a verb I recognise.");
    assert_eq!(answers[2], "That's not a verb I recognise.");
    assert_eq!(answers[3], "<\" player.win #command-end [cup]>");
    assert_eq!(answers[4], "That's not a verb I recognise.");
    assert_eq!(answers[5], "You are carrying nothing.");
}

#[test]
fn a_scope_can_speak_but_not_change_the_world() {
    let source = "The cup is an item in the den\ndef scope noisy {\n  say \"looking\"\n  contents of den\n}\ntries is a number\ndef scope meddling {\n  tries += 1\n  contents of den\n}\nwhen typing \"hear [x: noisy]\", say \"ok\"\nwhen typing \"spoil [x: meddling]\", say \"ok\"";
    let answers = play(source, 1, &["hear cup", "spoil cup"]);
    assert_eq!(answers[0], "looking\nok");
    assert!(answers[1].contains("would change the world") && answers[1].contains("scope") | answers[1].contains("meddling"), "{}", answers[1]);
}

#[test]
fn initialize_rolls_once_a_game() {
    let source = "The safe is an item in the den\nthe safe's code is 0\ndef initialize (x) when x is the safe = its code is a random number from 1 to 1000000\nwhen typing \"code\", say safe's code";
    let one = play(source, 1, &["code", "code", "restart", "code"]);
    let two = play(source, 2, &["code"]);
    assert_eq!(one[0], one[1]);
    assert_ne!(one[0], one[3]);
    assert_ne!(one[0], two[0]);
    assert_ne!(one[0], "0");
}

#[test]
fn undo_puts_back_the_dice_and_the_patterns() {
    let source = "when typing \"roll\", say a random number from 1 to 1000000\nwhen typing \"learn\" {\n  when typing \"sing\", say \"La.\"\n  say \"Learnt.\"\n}";
    let answers = play(source, 1, &["roll", "undo", "roll", "roll", "learn", "sing", "undo", "undo", "sing"]);
    assert_eq!(answers[0], answers[2]);
    assert_ne!(answers[2], answers[3]);
    assert_eq!(answers[5], "La.");
    assert_eq!(answers[8], "That's not a verb I recognise.");
}

#[test]
fn a_line_that_took_no_turn_is_not_undone() {
    let source = "The cup is an item in the den";
    let answers = play(source, 1, &["take cup", "blah", "undo", "i"]);
    assert_eq!(answers[3], "You are carrying nothing.");
}

#[test]
fn text_can_be_compiled_and_executed_on_purpose() {
    // A door to the programmer's language, left open for debugging
    let source = "def in root: #debug (line: phrase) #debug-end = say line\nwhen typing \"debug [words: rest]\", @execute(@tokenize(@concat-text(\"\\#debug \", words, \" \\#debug-end\")))";
    assert_eq!(play(source, 1, &["debug 2 + 2"]), ["4"]);
}

const LAB: &str = "gold is 2\nwhen typing \"run [code: rest]\" {\n  let answer be run source code\n  if answer is not nothing, say answer\n}\n";

#[test]
fn a_story_can_run_anything_source_can_have_in_it() {
    let run = |lines: &[&str]| play(LAB, 1, lines);
    // Ordinary code, whose answer is there to use
    assert_eq!(run(&["run gold * 21", "run gold is 5", "run gold", "run say \"Hi. [gold]\""]), ["42", "", "5", "Hi. 5"]);
    // New things, variables, patterns and rules, and undo takes them back
    assert_eq!(run(&["run The brick is an item in the den", "take brick", "undo", "undo", "take brick"])[1..], ["Taken.", "Undone.", "Undone.", "You can't see any such thing, unless you already have it."]);
    assert_eq!(run(&["run silver is 3", "run silver + 1"]), ["", "4"]);
    assert_eq!(run(&["run def doubled (x) = x * 2", "run doubled gold", "run replace def doubled (x) = x * 20", "run doubled gold"]), ["", "4", "", "40"]);
    assert_eq!(run(&["run when typing \"hum\", say \"Hmm.\"", "hum"])[1], "Hmm.");
    assert_eq!(run(&["run The opal is an item in the den", "run when taking the opal, say \"Shiny.\"", "take opal"])[2], "Shiny.\nTaken.");
    // What is new is set up as the rest were
    let weighty = format!("{LAB}weight is a property\ngem is a subclass of item\ngem's weight is 0\ndef initialize (x) when x is a gem = its weight += 7");
    assert_eq!(play(&weighty, 1, &["run The ruby is a gem in the den", "run ruby's weight"])[1], "7");
}

#[test]
fn source_with_a_mistake_in_it_changes_nothing() {
    let source = format!("{LAB}when typing \"both\" {{\n  say \"Before.\"\n  gold is 3\n  let kept be 1\n  kept is 2\n  run source \"gold is 9{{newline}}say 5{{newline}}say 1 / 0\"\n  say \"After, [gold] and [kept].\"\n}}\n").replace("{newline}", "[newline]");
    let source = format!("newline is @char-from-code(10)\n{source}");
    let said = play(&source, 1, &["run wibble", "run def broken = wibble wobble", "run broken", "both", "run gold", "run The brick is an item in the attic", "take brick"]);
    assert_eq!(said[0], "I can't read this from \"wibble\".");
    assert!(said[1].starts_with("I can't read this from \"wibble") && said[2].starts_with("I can't read this"), "{said:?}");
    // Not what was done or said before it, though
    assert_eq!(said[3], "Before.\nYou can't divide by zero.\nAfter, 3 and 2.");
    assert_eq!(said[4], "3");
    assert!(said[5].starts_with("I can't read this") && said[6].starts_with("You can't see any such thing"), "{said:?}");
    // In the story's own voice
    let own = format!("{LAB}replace def complain about source (mistake) = say \"The lab hums. [mistake]\"");
    assert_eq!(play(&own, 1, &["run wibble"]), ["The lab hums. I can't read this from \"wibble\"."]);
}

#[test]
fn source_can_stop_undo_and_set_off_rules() {
    let source = format!("{LAB}when gold becomes 0, say \"Broke.\"\nwhen gold becomes 7, run source \"wibble\"");
    assert_eq!(play(&source, 1, &["run gold is 0", "run gold is 1", "run gold is 0"]), ["Broke.", "", "Broke."]);
    // One mistake inside a rule doesn't stop the rest from being watched
    let said = play(&source, 1, &["run gold is 7", "run gold is 0", "run @undo()", "run gold"]);
    assert_eq!(said, ["I can't read this from \"wibble\".", "Broke.", "Undone.", "7"]);
}

#[test]
fn what_was_typed_is_the_players_own_line() {
    let source = "The red coin is an item in the den\nThe blue coin is an item in the den\nwhen typing \"echo [x: rest]\", say \"([what was typed])\"\nwhen taking something, say \"([what was typed])\"\nreplace def complaint about (report) when reason of report is \"verb\" = \"What does [what was typed] mean?\"";
    let said = play(source, 1, &["  Echo  \"Hi\" #now ", "wibble Wobble", "take coin", "red", "g"]);
    assert_eq!(said[0], "(Echo  \"Hi\" #now)");
    assert_eq!(said[1], "What does wibble Wobble mean?");
    assert!(said[3].starts_with("(red)\n"), "{said:?}");
    assert!(said[4].starts_with("(g)\n") || !said[4].contains('('), "{said:?}");
}

#[test]
fn a_hash_is_only_special_before_a_letter() {
    let source = "// see #bug and #2\nsay \"We're #1 in C# (# \\#winning \\ \\#2)\" // #really\nchips is 5 // #b\nsay chips // #last";
    assert_eq!(says(source), "We're #1 in C# (# #winning \\ #2)\n5\n");
    let message = error("say \"fine\"\nsay \"We are #winning today\"");
    assert!(message.starts_with("test.cas:3:") && message.contains("#winning is a metacharacter") && message.contains("write \\#."), "{message}");
}

#[test]
fn a_file_is_known_by_its_words() {
    let dir = std::env::temp_dir().join(format!("calmadventure-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    let write = |name: &str, text: &str| std::fs::write(dir.join(name), text).unwrap();
    write("help.cai", "say \"outer help\"\n");
    write("copy.cai", "// the same but for this\r\nsay   \"outer help\"\r\n");
    write("sub/help.cai", "say \"inner help\"\n");
    write("sub/part.cai", "use help.cai\n");
    write("story.cas", "use stdlib.cai\nuse help.cai\nuse copy.cai\nuse sub/part.cai\n");
    let path = dir.join("story.cas");
    let out = with_stack(move || {
        let mut vm = Vm::default();
        vm.compile_story(&path).unwrap_or_else(|e| panic!("{}", e.join("\n")));
        vm.take_output()
    });
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(out, "outer help\ninner help\n");
}

#[test]
fn a_story_file_plays_as_its_source_does() {
    with_stack(move || {
        let whole = || {
            let mut vm = Vm::default();
            vm.compile_text(&format!("use stdlib.cai\n{ROOM}The cup is an item in the den\nwhen taking the cup, say \"Clink.\""), "test.cas").unwrap();
            vm.world
        };
        let begin = |world| Game::start(world, 1, "unused.sav".into());
        let released = read_world(&write_world(&pack(whole(), true)).unwrap()).unwrap();
        for world in [from_file(whole()), released] {
            let (mut a, opening_a) = begin(whole());
            let (mut b, opening_b) = begin(world);
            assert_eq!(opening_a, opening_b);
            for line in ["take cup", "i", "undo", "look", "take moon", "undo"] {
                assert_eq!(a.turn(line), b.turn(line));
            }
        }
    });
}

#[test]
fn a_story_file_has_only_what_play_can_reach() {
    let length = |more: &str, release: bool| {
        let source = format!("use stdlib.cai\n{ROOM}{more}");
        with_stack(move || {
            let mut vm = Vm::default();
            vm.compile_text(&source, "test.cas").unwrap();
            write_world(&pack(vm.world, release)).unwrap().len()
        })
    };
    let small = length("", true);
    assert!(small < length("", false));
    assert!(small < 12_000, "{small}");
    // Compiling what is typed needs every pattern there is
    let typed = "def #x (code: phrase) = code\nwhen typing \"do [words: rest]\", @execute(@tokenize(\"\\#x [words]\"))";
    assert!(length(typed, true) > small * 3 / 2);
}

#[test]
fn a_story_can_be_listed() {
    let text = with_stack(|| {
        let (world, _) = compile(&format!("{ROOM}The cup is an item in the den\ngold is 5\nwhen taking the cup, gold += 1")).unwrap();
        calmadventure::list::story(&world, 0)
    });
    for wanted in [": cup, of class ", ": gold: 5", "\nClosures\n1\n", "\n#command-start", "@add"] {
        assert!(text.contains(wanted) || text.contains(&wanted.replace("\n#", ": #")), "no {wanted}");
    }
}

/// What is written to it can still be read afterwards.
#[derive(Clone, Default)]
struct Written(std::rc::Rc<std::cell::RefCell<Vec<u8>>>);

impl std::io::Write for Written {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.borrow_mut().extend(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Play over the JSON protocol, giving every message sent back.
fn glk(source: &str, messages: &[serde_json::Value]) -> Vec<serde_json::Value> {
    let source = format!("{ROOM}{source}");
    let input: String = messages.iter().map(|m| format!("{m}\n")).collect();
    let output = with_stack(move || {
        let (world, _) = compile(&source).unwrap_or_else(|e| panic!("{e}"));
        let output = Written::default();
        calmadventure::glk::play(world, 1, std::io::Cursor::new(input), output.clone()).unwrap();
        output.0.take()
    });
    serde_json::Deserializer::from_slice(&output).into_iter().map(|m| m.unwrap()).collect()
}

/// Play a story with a line for each thing it wants, whether that is a
/// command or `@input`. Gives all that is shown, with what is typed.
fn play_reading(source: &str, lines: &[&str]) -> String {
    use std::cell::RefCell;
    use std::rc::Rc;
    let source = source.to_string();
    let lines: Vec<String> = lines.iter().rev().map(|l| l.to_string()).collect();
    with_stack(move || {
        let mut vm = Vm::default();
        vm.compile_text(&source, "test.cas").unwrap_or_else(|e| panic!("{}", e.join("\n")));
        let (lines, shown) = (Rc::new(RefCell::new(lines)), Rc::new(RefCell::new(String::new())));
        let next = {
            let (lines, shown) = (lines.clone(), shown.clone());
            move |said: &str| {
                let line = lines.borrow_mut().pop();
                *shown.borrow_mut() += &format!("{said}>{}\n", line.as_deref().unwrap_or("(none)"));
                line
            }
        };
        let (mut game, opening) = Game::start_reading(from_file(vm.world), 1, "unused.sav".into(), Some(Box::new(next.clone())));
        let mut said = opening;
        while !game.over {
            let Some(line) = next(&said) else { break };
            said = game.turn(&line);
        }
        shown.take()
    })
}

#[test]
fn a_turn_can_ask_for_a_line() {
    let source = "use ministdlib.cai\nwho is a text\nreplace def introduction {\n  who is ask \"What's your name?\"\n  say \"Hello, [who].\"\n}\nwhen typing \"rename\" {\n  say \"New name: \" without a new line\n  who is @input()\n  say \"[who], then.\"\n}\nwhen typing \"who\", say who";
    let shown = play_reading(source, &["  Viv ", "who", "rename", "Rory", "who", "undo", "undo", "who", "restart", "Ann", "who", "rename"]);
    assert_eq!(shown, "What's your name?\n>  Viv \nHello, Viv.\n>who\nViv\n>rename\nNew name: >Rory\nRory, then.\n>who\nRory\n>undo\nUndone.\n>undo\nUndone.\n>who\nViv\n>restart\nWhat's your name?\n>Ann\nHello, Ann.\n>who\nAnn\n>rename\nNew name: >(none)\n");

    // Only play has someone to ask, and only when it is that moment's turn
    assert!(error("say @input()").contains("nobody to type a line"));
    let said = play("when typing \"wave [x: digits]\", say \"You wave.\"\nreplace def status line = @input()\nwhen typing \"ask\", say @input()", 1, &["wave 1", "ask"]);
    assert!(said[1].contains("nobody to type a line"), "{}", said[1]);
}

#[test]
fn another_program_can_be_asked_for_a_line() {
    use serde_json::json;
    let line = |text: &str| json!({"type": "line", "gen": 1, "window": 2, "value": text});
    let source = "when typing \"sign\" {\n  let name be ask \"Who?\"\n  say \"Name: \" without a new line\n  say \"[name] [@input()].\"\n}";
    let said = glk(source, &[json!({"type": "init", "gen": 0}), line("sign"), line("Vox"), json!({"type": "arrange"}), line("Day"), line("quit")]);
    let style = |style: &str, text: &str| json!({"content": [{"style": style, "text": text}]});
    let typed = |text: &str| json!({"append": true, "content": [{"style": "input", "text": text}]});
    assert_eq!(said.len(), 5);
    assert_eq!(said[1]["content"][1]["text"], json!([typed("sign"), style("normal", "Who?"), style("normal", ">")]));
    assert_eq!(said[1]["input"][0]["gen"], 2);
    assert_eq!(said[2]["content"][1]["text"], json!([typed("Vox"), style("normal", "Name: ")]));
    assert_eq!(said[3]["content"][1]["text"], json!([typed("Day"), style("normal", "Vox Day."), {}, style("normal", ">")]));
    assert!(said[4].get("input").is_none());
}

#[test]
fn another_program_plays_the_sounds() {
    use serde_json::json;
    let line = |text: &str| json!({"type": "line", "gen": 1, "window": 2, "value": text});
    let source = "play music \"den.ogg\"\n\
        when typing \"open\" {\n  play sound \"door.ogg\"\n  play sound \"[1 + 1].wav\" at volume 5 * 10\n}\n\
        when typing \"dance\", play music \"dance.ogg\" at volume 40\nwhen typing \"hush\" {\n  stop all sounds\n  stop the music\n}\n\
        when typing \"sign\" {\n  play sound \"pen.ogg\"\n  say ask \"Who?\"\n  play sound \"blot.ogg\"\n}\n\
        when typing \"shout\", play sound \"a.ogg\" at volume 101\nwhen typing \"look around\", @begin-turn()";
    let said = glk(source, &[
        json!({"type": "init", "gen": 0}), line("open"), line("dance"), line("wait"), line("undo"), line("undo"), line("hush"),
        line("sign"), line("Viv"), line("shout"), line("restart"),
    ]);
    let heard: Vec<_> = said.iter().map(|update| (update.get("sounds").cloned(), update.get("music").cloned())).collect();
    let den = Some(json!({"file": "den.ogg", "volume": 100}));
    let one = |file: &str| Some(json!([{"file": file, "volume": 100}]));
    assert_eq!(heard, [
        (None, den.clone()),
        (Some(json!([{"file": "door.ogg", "volume": 100}, {"file": "2.wav", "volume": 50}])), None),
        (None, Some(json!({"file": "dance.ogg", "volume": 40}))),
        (None, None),
        // The wait, and then the dance
        (None, None),
        (None, den.clone()),
        (Some(json!([{"stop": true}])), Some(json!(null))),
        (one("pen.ogg"), None),
        (one("blot.ogg"), None),
        (None, None),
        (None, den),
    ]);
    assert!(said[9].to_string().contains("the volume of a sound is a number from 0 to 100"), "{}", said[9]);
}

#[test]
fn another_program_can_play_it() {
    use serde_json::json;
    let line = |text: &str| json!({"type": "line", "gen": 1, "window": 2, "value": text});
    let path = std::env::temp_dir().join(format!("ca-test-{}.sav", std::process::id()));
    let file = |path: Option<&str>| json!({"type": "specialresponse", "response": "fileref_prompt", "value": path});
    let source = "The cup is an item in the den\nreplace def status line = \"[location of player], [turns]\"";
    let said = glk(source, &[
        json!({"type": "init", "gen": 0}), line("take cup"), line("save"), file(path.to_str()), line("drop cup"),
        line("restore"), file(path.to_str()), line("i"), line("save"), file(None), line("quit"), line("look"),
    ]);
    std::fs::remove_file(&path).unwrap();
    assert_eq!(said.len(), 11);
    assert_eq!(said[0]["windows"][1]["id"], 2);
    assert_eq!(said[0]["content"][1]["text"][0], json!({"content": [{"style": "normal", "text": "Den"}]}));
    assert_eq!(said[1]["content"][0]["lines"][0], json!({"line": 0, "content": [{"style": "normal", "text": "Den, 1"}]}));
    assert_eq!(said[1]["content"][1]["text"], json!([
        {"append": true, "content": [{"style": "input", "text": "take cup"}]},
        {"content": [{"style": "normal", "text": "Taken."}]}, {}, {"content": [{"style": "normal", "text": ">"}]},
    ]));
    assert_eq!(said[1]["input"], json!([{"id": 2, "gen": 2, "type": "line", "maxlen": 1000}]));
    assert_eq!(said[2]["specialinput"], json!({"type": "fileref_prompt", "filemode": "write", "filetype": "save"}));
    assert!(said[2].get("input").is_none());
    assert_eq!(said[3]["content"][1]["text"][0]["content"][0]["text"], "Saved.");
    assert_eq!(said[7]["content"][1]["text"][1]["content"][0]["text"], "You are carrying a cup.");
    assert_eq!(said[9]["content"][1]["text"][0]["content"][0]["text"], "Never mind.");
    assert!(said[10].get("input").is_none());
}

const PEOPLE: &str = "Ann is a person\nBob is a person\nCat is a person\nThe ring is an item\nThe orb is an item\n\
    friends relates many people to many people, undirected\nspouse relates one person to one person, undirected\n\
    owner relates many items to one person, with inverse belongings\nliking relates many people to many people\n\
    desk relates one person to one item, with inverse sitter\nboss relates many people to one person, with inverse staff, without loops\n";

#[test]
fn things_can_be_related() {
    for (told, asked, wanted) in [
        // Undirected
        ("Bob's friends contains Ann", "Ann's friends", "Bob"),
        ("Bob's friends contains Ann\nBob's friends contains Ann\nCat's friends contains Bob", "Bob's friends", "Ann and Cat"),
        ("Bob's friends is [Ann, Cat]\nremove Bob from Ann's friends", "Bob's friends", "Cat"),
        ("Bob's friends is [Ann, Cat]\nnot (Bob's friends contains Ann)", "Bob's friends", "Cat"),
        // Only one at each end: a new one takes the place of both the old
        ("Ann's spouse is Bob\nAnn's spouse is Cat", "[Ann's spouse, Bob's spouse, Cat's spouse]", "Cat, , and Ann"),
        ("Ann's spouse is Bob\nCat's spouse is Bob", "[Ann's spouse, Bob's spouse, Cat's spouse]", ", Cat, and Bob"),
        ("Ann's desk is the ring\nBob's desk is the ring", "[Ann's desk, Bob's desk, the ring's sitter]", ", ring, and Bob"),
        // From either end
        ("Bob's belongings contains the ring\nAnn's belongings contains the ring", "[the ring's owner, count of Bob's belongings]", "Ann and 0"),
        ("the ring's owner is Bob\nthe orb's owner is Bob\nBob's belongings is []", "the ring's owner", ""),
        // Directed
        ("Bob's liking contains Ann", "[count of Bob's liking, count of Ann's liking]", "1 and 0"),
        ("Ann's boss is Bob\nBob's boss is Cat", "Bob's staff", "Ann"),
    ] {
        assert_eq!(says(&format!("{PEOPLE}{told}\nsay {asked}")), format!("{wanted}\n"), "{told}");
    }
    let wrong = |line: &str| error(&format!("{PEOPLE}{line}"));
    assert!(wrong("Ann's boss is Bob\nBob's boss is Cat\nCat's boss is Ann").contains("Cat's boss can't lead back to itself"));
    assert!(wrong("Ann's staff contains Ann").contains("can't lead back to itself"));
    assert!(wrong("the ring's owner is the orb").contains("belongings\" belongs to people, and the orb isn't one"));
    assert!(wrong("Bob's friends is Ann").contains("it can only be a list of objects. To add one, say: add x to y's friends"));
    assert!(wrong("Bob's friends contains 5").contains("it can only have objects in it"));
    assert!(wrong("pal relates many people to one person, undirected").contains("needs both ends to be the same"));
    assert!(wrong("pal relates many people to many items, undirected").contains("both ends are the same class"));
}

const USING: &str = "using relates many people to many items, with inverse users\n";
const VERBS: &str = "to use and to be using mean using\nto own means belongings\nto be fond of, to like, and to look up to mean liking\n\
    to sit at means desk\n";

/// Each is what is told, what is asked, and what that says. The verbs are
/// made last, as they can be used above that.
fn verbs_say(cases: &[(&str, String, &str)]) {
    for (told, asked, wanted) in cases {
        assert_eq!(says(&format!("{PEOPLE}{USING}{told}\n{asked}\n{VERBS}")), format!("{wanted}\n"), "{told}: {asked}");
    }
}

fn yes(fact: &str) -> String {
    format!("if {fact}, say 1 else say 0")
}

#[test]
fn relations_can_have_verbs() {
    verbs_say(&[
        ("Bob uses the ring", yes("Bob is using the ring"), "1"),
        ("Bob is using the ring", yes("Bob uses the ring"), "1"),
        ("Bob is using the ring", "say the ring's users".into(), "Bob"),
        ("Bob uses the ring\nBob uses the ring\nBob uses the orb", "say Bob's using".into(), "ring and orb"),
        ("Bob uses the ring", yes("Ann uses the ring"), "0"),
        // Of more than one word, though looking is an action
        ("Ann looks up to Bob", yes("Ann is fond of Bob and Ann likes Bob and not Bob likes Ann"), "1"),
        // Where there can only be one, and from the other end
        ("Ann sits at the ring\nAnn sits at the orb", "say Ann's desk".into(), "orb"),
        ("Bob owns the ring", "say the ring's owner".into(), "Bob"),
    ]);
}

#[test]
fn verbs_of_relations_can_be_denied() {
    verbs_say(&[
        ("Bob uses the ring", yes("Bob doesn't use the orb"), "1"),
        ("Bob uses the ring", yes("Bob does not use the ring"), "0"),
        ("Bob uses the ring", yes("Bob is not using the ring"), "0"),
        ("Bob uses the ring", yes("Bob isn't using the orb"), "1"),
        ("Bob uses the ring\nBob doesn't use the ring", yes("Bob uses the ring"), "0"),
        ("Bob uses the ring\nBob is not using the ring", yes("Bob uses the ring"), "0"),
        ("Ann sits at the ring\nAnn doesn't sit at the orb", "say Ann's desk".into(), "ring"),
        ("Ann sits at the ring\nAnn doesn't sit at the ring", yes("Ann sits at the ring"), "0"),
    ]);
}

#[test]
fn verbs_of_relations_take_descriptions() {
    verbs_say(&[
        ("Bob uses the ring", yes("someone uses the ring"), "1"),
        ("Bob uses the ring", yes("someone uses the orb"), "0"),
        ("Bob uses the ring", yes("Bob uses an item"), "1"),
        ("Bob uses the ring", yes("Ann uses something"), "0"),
        ("Bob uses the ring", yes("Ann doesn't use anything"), "1"),
        ("Bob uses the ring", "say people where it uses the ring".into(), "Bob"),
    ]);
}

#[test]
fn verbs_of_relations_can_be_wrong() {
    let wrong = |line: &str| error(&format!("{PEOPLE}{line}"));
    assert!(wrong("to like means likking").contains("likking isn't a relation"));
    assert!(wrong("to like means description").contains("description isn't a relation"));
    assert!(wrong("to like means liking\nto like means friends").contains("\"likes\" already means something else"));
    for verb in ["take", "be taking"] {
        assert!(wrong(&format!("to {verb} means belongings")).contains("taking is an action"));
    }
    for verb in ["on", "On", "and", "is", "with", "onto", "be a"] {
        assert!(wrong(&format!("to {verb} means liking")).contains("insane request"), "{verb}");
    }
    for verb in ["have", "contain", "be keen on", "sit on", "mind"] {
        assert_eq!(says(&format!("{PEOPLE}to {verb} means liking")), "", "{verb}");
    }
    assert!(wrong("to like means liking\nBob likes 5").contains("it can only have objects in it"));
}

#[test]
fn verbs_of_relations_work_in_play() {
    let source = format!("{PEOPLE}{USING}{VERBS}when typing \"use\", Bob uses the ring\nwhen typing \"stop\", Bob doesn't use the ring\n\
        when typing \"who\", say \"[if Bob is using the ring, \"yes\" else \"no\"]/[if someone uses an item, \"yes\" else \"no\"]\"");
    let said = play(&source, 1, &["who", "use", "who", "stop", "undo", "who", "stop", "who"]);
    assert_eq!(said, ["No/no", "", "Yes/yes", "", "Undone.", "Yes/yes", "", "No/no"]);
}

#[test]
fn verbs_of_relations_can_be_plural() {
    let guards = "The guards is a person\nthe guards's pronouns are plural\n";
    for (told, asked, wanted) in [
        ("the guards use the ring", yes("the guards are using the ring and the guards don't use the orb"), "1"),
        ("the guards are using the ring", yes("the guards aren't using the ring or the guards are not using the ring"), "0"),
        ("the guards use the ring\nthe guards do not use the ring", yes("the guards use the ring"), "0"),
        ("the guards look up to Bob", yes("the guards are fond of Bob"), "1"),
    ] {
        assert_eq!(says(&format!("{PEOPLE}{USING}{guards}{told}\n{asked}\n{VERBS}")), format!("{wanted}\n"), "{told}: {asked}");
    }
}

#[test]
fn facts_can_be_plural() {
    let guards = "The guards are a person in the den\nthe guards's pronouns are plural\nThe lamp is an item in the den\nlit is an adjective\n\
        def (x) is heavy = x's weight > 5\nweight is a property\nThe cave is a room\nchips are 100\n";
    for (told, asked, wanted) in [
        ("the guards are lit", yes("the guards are lit and the guards is lit"), "1"),
        ("the guards are lit\nthe guards are not lit", yes("the guards are not lit"), "1"),
        ("the guards are lit", yes("the guards are not lit"), "0"),
        ("the guards are in the cave", yes("the guards are in the cave and the guards are not in the den"), "1"),
        ("the lamp is in the guards", yes("the guards have the lamp"), "1"),
        ("the guards's weight is 9", yes("the guards are heavy and the guards are a heavy person"), "1"),
        ("chips are 90", "say chips".into(), "90"),
        // One that says "are" goes first
        ("def (x) is ready = false\ndef (x) are ready = true", yes("the guards are ready and not the guards is ready"), "1"),
        // What is given to a class is given to all of it
        ("coin is a subclass of item\nThe penny is a coin\ncoins are lit", yes("the penny is lit"), "1"),
    ] {
        assert_eq!(says(&format!("{ROOM}{guards}{told}\n{asked}")), format!("{wanted}\n"), "{told}: {asked}");
    }
    for line in ["the gaurds are lit", "Ann and Bob are people", "suit are propertys"] {
        assert!(error(&format!("{ROOM}{guards}{line}")).contains("I can't read this"), "{line}");
    }
    let source = "The guards are a person in the den\nlit is an adjective\nwhen the guards become lit, say \"on\"\n\
        when the guards become not lit, say \"off\"\nwhen typing \"light\", the guards are lit\nwhen typing \"dim\", the guards are not lit";
    assert_eq!(play(source, 1, &["light", "light", "dim"]), ["on", "", "off"]);
}

#[test]
fn actions_can_be_plural() {
    let source = "The guards is a person in the den\nthe guards's pronouns are plural\nThe lamp is an item in the den\nlit is an adjective\n\
        The rock is an item in the den\nthe rock is fixed\n\
        when the guards try to take the lamp, say \"try\"\nwhen the guards are taking the lamp, say \"taking\"\n\
        when the guards have taken the lamp, say \"taken\"\nwhen the guards fail to take the rock, say \"fail\"\n\
        when typing \"go on\", the guards take the lamp\nwhen typing \"heave\", the guards take the rock\n\
        when typing \"open\" {\n  the guards drop the lamp\n  the guards are lit\n}\n\
        when typing \"ask\" {\n  if the guards have taken the lamp, say 1\n  if the guards have not taken the lamp, say 2\n\
          if the guards were taking the lamp in the last 3 turns, say 3\n  if the guards were not taking the lamp, say 4\n\
          if the guards were trying to take the rock in the last 9 turns, say 5\n  if the guards have been lit, say 6\n  if the guards were never lit, say 7\n}";
    let said = play(source, 1, &["ask", "go on", "ask", "heave", "open", "ask"]);
    assert_eq!(said[0], "2\n4\n7");
    assert_eq!(said[1].lines().filter(|l| ["try", "taking", "taken"].contains(l)).collect::<Vec<_>>(), ["try", "taking", "taken"]);
    assert_eq!(said[2], "1\n3\n4\n7");
    assert!(said[3].contains("fail"), "{}", said[3]);
    assert_eq!(said[5], "1\n4\n5\n6");
}

#[test]
fn verbs_of_relations_are_moments() {
    let source = format!("{PEOPLE}{USING}{VERBS}\
        when Bob uses the ring, say \"on\"\nwhen Bob isn't using the ring, say \"off\"\n\
        when someone (called x) uses the ring, say \"[x] has it\"\nwhen someone (called x) doesn't use the ring, say \"[x] lets go\"\n\
        when Bob uses something (called y), say \"Bob: [y]\"\nwhen Bob doesn't use anything, say \"idle\"\n\
        when Ann sits at the orb, say \"sat\"\n\
        when waiting and Bob uses the ring, say \"still\"\n\
        when typing \"use\", Bob uses the ring\nwhen typing \"orb\", Bob is using the orb\nwhen typing \"stop\", Bob doesn't use the ring\n\
        when typing \"drop\", Bob's using is []\nwhen typing \"ann\", the ring's users contains Ann\nwhen typing \"sit\", Ann sits at the orb");
    let said = play(&source, 1, &["use", "use", "z", "orb", "stop", "z", "drop", "ann", "sit"]);
    let lines = |at: usize| {
        let mut lines: Vec<&str> = said[at].lines().collect();
        lines.sort_unstable();
        lines
    };
    assert_eq!(lines(0), ["Bob has it", "Bob: ring", "on"]);
    assert_eq!(said[1], "");
    assert!(said[2].contains("still"), "{}", said[2]);
    assert_eq!(said[3], "Bob: orb");
    assert_eq!(lines(4), ["Bob lets go", "off"]);
    assert!(!said[5].contains("still"), "{}", said[5]);
    assert_eq!(said[6..], ["idle", "Ann has it", "sat"]);
}

#[test]
fn moments_of_verbs_can_be_wrong() {
    let wrong = |rule: &str| error(&format!("{PEOPLE}{USING}{VERBS}when {rule}, say 1"));
    assert!(wrong("someone uses something").contains("has to name the object at one end"));
    assert!(wrong("Bob uses the ring and Ann likes Bob").contains("needs something that happens"));
}

#[test]
fn relations_are_watched_and_undone() {
    let source = format!("{PEOPLE}def (x) likes (y) = x's liking contains y\n\
        when Ann's friends becomes empty, say \"Alone.\"\n\
        when typing \"meet\", Bob's friends contains Ann\nwhen typing \"part\", remove Bob from Ann's friends\n\
        when typing \"like\", Ann likes Bob\nwhen typing \"unlike\", not Ann likes Bob\n\
        when typing \"who\", say \"[Ann's friends]/[Bob's friends]/[if Ann likes Bob, \"yes\" else \"no\"]\"");
    let said = play(&source, 1, &["meet", "who", "part", "undo", "who", "like", "who", "unlike", "who"]);
    assert_eq!(said, ["", "Bob/Ann/no", "Alone.", "Undone.","Bob/Ann/no", "", "Bob/Ann/yes", "", "Bob/Ann/no"]);
}

const CITIES: &str = "city is a subclass of entity\nroads relates many cities to many cities, undirected\n\
    Leeds is a city\nYork is a city\nHull is a city\nGhent is a city\nLeeds's roads is [York, Hull]\nYork's roads contains Hull\n\
    the link from Leeds to York by roads is 25\nthe link from Hull to York by roads is 38\nthe link from Leeds to Hull by roads is 90\n";

#[test]
fn links_carry_values_and_paths_follow_them() {
    for (code, wanted) in [
        ("say the link from York to Hull by roads", "38"),
        ("say type of the link from York to Ghent by roads", "nothing"),
        ("say the path from Leeds to Hull by roads", "York and Hull"),
        ("say the distance from Hull to Leeds by roads", "63"),
        ("say count of the path from Leeds to Leeds by roads", "0"),
        ("say type of the path from Leeds to Ghent by roads", "nothing"),
        ("if there is no path from Leeds to Ghent by roads, say 1", "1"),
        ("if there is a path from Leeds to Hull by roads, say 1", "1"),
        // A link takes what it carries with it
        ("Leeds's roads is [Hull]\nLeeds's roads is [York, Hull]\nsay type of the link from York to Leeds by roads", "nothing"),
        ("def cost of (how) from (here) to (there) for (who) when there is York = nothing\nsay the path from Leeds to Hull by roads", "Hull"),
        // From either end of a directed one, and both ways through one
        ("teaches relates many cities to one city, with inverse pupils\nLeeds's teaches is York\nthe link from Leeds to York by teaches is 7\n\
          say the link from York to Leeds by pupils", "7"),
        ("teaches relates many cities to one city, with inverse pupils\nLeeds's teaches is York\nHull's teaches is York\n\
          say the path from Leeds to Hull by [teaches, pupils]", "York and Hull"),
    ] {
        assert_eq!(says(&format!("{ROOM}{CITIES}{code}")), format!("{wanted}\n"), "{code}");
    }
    for (code, wanted) in [
        ("the link from Leeds to Ghent by roads is 3", "no link between them"),
        ("the link from Leeds to York by roads is -1\nsay the path from Leeds to Hull by roads", "can't be less than 0"),
        ("the link from Leeds to York by roads is \"x\"\ndef cost of (how) from (here) to (there) for (who) when there is York = \"x\"\n\
          say the path from Leeds to Hull by roads", "has to be a number"),
        ("say the path from Leeds to Hull by description", "description isn't a relation"),
    ] {
        let message = error(&format!("{ROOM}{CITIES}{code}"));
        assert!(message.contains(wanted), "{code}: {message}");
    }
}

const HOUSE: &str = "The study is a room\nThe study is north of the den\nThe attic is a room\nThe attic is north of the study\n\
    The attic is up of the study\nThe cellar is a room\nThe cellar is down of the den through the trapdoor\nThe trapdoor is a door\n\
    The oak door is a door between the den and the study\nthe oak door is lockable\nthe oak door is locked\n\
    The brass key is a door-key in the den\nthe oak door's matching key is the brass key\nThe guard is a person in the study\n";

#[test]
fn routes_go_round_locked_doors() {
    for (code, wanted) in [
        ("say the route from the study to the attic", "north"),
        ("say the way south from the attic", "study"),
        ("say the way down from the attic", "study"),
        ("say the route from the den to the cellar", "down"),
        ("if there is no route from the den to the attic, say 1", "1"),
        ("say the path from the den to the attic for the guard", ""),
        ("move the brass key to the guard\nsay the path from the den to the attic for the guard", "study and attic"),
        ("the oak door is not locked\nsay the route from the den to the attic", "north and north"),
        ("the oak door's matching key is nothing\nif there is no route from the den to the attic, say 1", "1"),
        ("the oak door's matching key is nothing\nif there is no route from the den to the attic for the guard, say 1", "1"),
        ("if the oak door is between the study and the den, say 1", "1"),
        ("if the oak door is not between the cellar and the den, say 1", "1"),
        ("say doors of the den", "oak door and trapdoor"),
        // An exit takes its door with it
        ("the way north from the den is the cellar\nsay doors of the den", "trapdoor"),
    ] {
        assert_eq!(says(&format!("{ROOM}{HOUSE}{code}")), format!("{wanted}\n"), "{code}");
    }
    assert!(error(&format!("{ROOM}{HOUSE}The gate is a door between the attic and the cellar")).contains("aren't next to each other"));
}

#[test]
fn doors_are_in_the_way() {
    let source = format!("{HOUSE}when there becomes a route from the den to the study, say \"The way is clear.\"\n");
    let said = play(&source, 1, &[
        "n", "take oak door", "open oak door", "take key", "unlock oak door with key", "undo", "unlock oak door with key",
        "n", "open it", "n", "close door", "s", "open door", "s", "d",
    ]);
    assert_eq!(said, [
        "The oak door is closed.", "That's fixed in place.", "It seems to be locked.", "Taken.",
        "The way is clear.\nYou unlock the oak door.", "Undone.", "The way is clear.\nYou unlock the oak door.",
        "The oak door is closed.", "You open the oak door.", "Study\nYou can see a guard and an oak door here.",
        "You close the oak door.", "The oak door is closed.", "You open the oak door.",
        "Den\nYou can see an oak door and a trapdoor here.", "The trapdoor is closed.",
    ]);
}

#[test]
fn a_storys_command_goes_before_the_librarys() {
    let source = "The iron key is an item in the den\nThe red coin is an item in the den\nThe blue coin is an item in the den\nThe box is a container in the den\nthe box is open\n\
        when typing \"look\", say \"my look\"\nwhen typing \"out\", say \"my out\"\nwhen typing \"n\", say \"my n\"\n\
        when typing \"take iron key\", say \"my key\"\nwhen typing \"put iron key in [x: reachable]\", say \"my put\"\n\
        when typing \"undo\", say \"my undo\"\nwhen typing \"get [x: ground]\", say \"my get\"\n\
        when typing \"hum/sing\", say \"first\"\nwhen typing \"hum\", say \"second\"\n";
    let last = |lines: &[&str]| play(source, 1, lines).pop().unwrap();
    for (line, wanted) in [
        // As good a fit as the library's, and newer
        ("look", "my look"),
        ("undo", "my undo"),
        ("get iron key", "my get"),
        ("hum", "second"),
        ("sing", "first"),
        // Written out, where the library's has a hole
        ("out", "my out"),
        ("n", "my n"),
        ("north", "You can't go that way."),
        ("take iron key", "my key"),
        ("take key", "Taken."),
        ("put iron key in box", "my put"),
    ] {
        assert_eq!(last(&[line]), wanted, "{line}");
    }
    // Which object is meant is still for the player to say
    assert_eq!(last(&["take coin"]), "Which do you mean, the red coin or the blue coin?");
    assert_eq!(last(&["get coin"]), "Which do you mean, the red coin or the blue coin?");
    assert_eq!(last(&["get coin", "red"]), "my get");
}

#[test]
fn within_is_about_place_and_not_sight() {
    let source = "sector is a subclass of entity\nplanet is a subclass of entity\nship is a subclass of item\nships are fixed\n\
        The Reach is a sector\nMaro is a planet in the Reach\nthe den is in Maro\nThe Wren is a ship in the den\n\
        The hold is a room in the Wren\nThe box is a container in the hold\nthe box is openable\nThe coin is an item in the box\nThe crate is an item in the hold\n\
        when typing \"where\", say all items within the Reach where it is not a ship and it is not player\nwhen typing \"aboard\", player is in the hold\n\
        when typing \"launch\", the Wren is in the Reach\nwhen typing \"planet\", if the crate is within Maro {say \"yes\"} else {say \"no\"}\n\
        when typing \"count\", say count of (all rooms within the Reach)\n";
    let last = |lines: &[&str]| play(source, 1, lines).pop().unwrap();
    // Neither a shut box nor being carried makes any difference
    assert_eq!(last(&["where"]), "box, crate, and coin");
    assert_eq!(last(&["aboard", "take crate", "where"]), "box, crate, and coin");
    assert_eq!(last(&["aboard", "take crate", "planet"]), "yes");
    assert_eq!(last(&["aboard", "take crate", "launch", "planet"]), "no");
    assert_eq!(last(&["launch", "where"]), "box, crate, and coin");
    assert_eq!(last(&["count"]), "2");
    // But the hold can't be seen from outside the ship, or into a shut box
    assert_eq!(last(&["take crate"]), "You can't see any such thing, unless you already have it.");
    assert_eq!(last(&["x hold"]), "You can't see any such thing.");
    assert_eq!(last(&["take all"]), "There is nothing to do that with.");
    assert_eq!(last(&["look"]), "Den\nYou can see a Wren here.");
    assert_eq!(last(&["aboard", "x coin"]), "You can't see any such thing.");
    assert_eq!(last(&["aboard", "open box", "x coin"]), "You see nothing special about the coin.");
}

#[test]
fn within_is_a_fact_as_in_is() {
    let start = "use stdlib.cai\nThe den is a room\nship is a subclass of container\nThe Wren is a ship in the den\nThe box is a container in the Wren\n\
        The pin is an item in the box\nThe cup is an item in the den\n";
    for (test, wanted) in [
        ("the pin is within the den", true),
        ("the pin is within the Wren and the pin is within the box", true),
        ("the cup is within the Wren", false),
        ("the cup is not within the Wren", true),
        ("the pin is within a ship", true),
        ("the cup is within a ship", false),
        ("the cup is not within a ship", true),
        ("the pin and the box are within the Wren", true),
        ("every item within the box is within the Wren", true),
        ("no ship is within the box", true),
    ] {
        let said = says(&format!("{start}if {test} {{say \"yes\"}} else {{say \"no\"}}"));
        assert_eq!(said.trim_end(), if wanted { "yes" } else { "no" }, "{test}");
    }
    assert!(error(&format!("{start}the cup is within the Wren")).contains("it doesn't say exactly where"));
}

#[test]
fn a_list_begins_where_its_place_is() {
    let start = "dog is a subclass of item\nbig is an adjective\nThe kennel is a container in the den\nRex is a dog in the kennel\n\
        The ball is an item in the kennel\nFido is a dog in the den\nSpot is a dog in the kennel\nRex is big\nFido is big\n\
        L is [Spot, the ball, Rex]\n";
    for (code, wanted) in [
        ("for each dog in the kennel (x), say x", "Rex\nSpot"),
        ("for every dog in the kennel, say it", "Rex\nSpot"),
        ("for each big dog in the kennel (x), say x", "Rex"),
        ("for each dog that is big (x), say x", "Rex\nFido"),
        ("for each dog in L (x), say x", "Spot\nRex"),
        ("for each x in L, say x", "Spot\nball\nRex"),
        ("for each x in the kennel, say x", "Rex\nball\nSpot"),
        ("for each n in 1 to 2, say n", "1\n2"),
        ("say all dogs in the kennel", "Rex and Spot"),
        ("say all dogs in L", "Spot and Rex"),
        ("say all dogs in the den", "Fido"),
        ("say all dogs within the den", "Fido, Rex, and Spot"),
        ("say dogs that are in L", "Spot and Rex"),
        ("say dogs where big and in the kennel", "Rex"),
        ("say dogs that are in L and in the kennel", "Spot and Rex"),
        ("say dogs that are in L and big and in the kennel", "Rex"),
        ("say dogs that are not big and visible and in L", "Spot"),
        ("say all dogs that are big and in the kennel", "Rex"),
        ("for each dog that is not big and in the kennel (x), say x", "Spot"),
        ("say dogs where it is not big and it is in L", "Spot"),
        ("say dogs that are in the kennel and in L", "Rex and Spot"),
        ("say dogs where in the kennel or big", "Rex, Fido, and Spot"),
        ("say dogs that are not in the kennel", "Fido"),
        ("say L where big or in the den", "Rex"),
        ("say L where in the kennel", "Spot, ball, and Rex"),
        ("say everything in the den", "player, kennel, and Fido"),
    ] {
        assert_eq!(says(&format!("{ROOM}{start}{code}")), format!("{wanted}\n"), "{code}");
    }
    assert!(error("for each item in [1, 2], say it").contains("1 isn't an object, so it can't be of a class"));
    // Each form tests only the two dogs in the kennel, and not all three, nor
    // the ball: "counted" is always true, and counts how often it is asked
    let counted = "tried is a number\ndef (x) is counted {\n  tried += 1\n  true\n}\nSpot is not big\n";
    for (code, wanted) in [
        ("if every counted dog in the kennel is an item, say 1", 2),
        ("if all counted dogs in the kennel are items, say 1", 2),
        ("if no counted dog in the kennel is a room, say 1", 2),
        ("if there is no counted dog in the kennel that is a room, say 1", 2),
        ("if some counted dog in the kennel is a room, say 0 else say 1", 2),
        ("if some counted dog is in the kennel and 1 is 1, say 1", 1),
        ("if (count of all counted dogs in the kennel) is 2, say 1", 2),
        ("if count of (dogs where counted and in the kennel) is 2, say 1", 2),
        ("if count of (dogs that are counted and in L) is 2, say 1", 2),
        ("if (count of all counted dogs) is 3, say 1", 3),
        ("if (count of all counted dogs within the den) is 3, say 1", 3),
        ("if count of (dogs where counted and it is a dog or big) is 3, say 1", 3),
    ] {
        assert_eq!(says(&format!("{ROOM}{start}{counted}{code}\nsay tried")), format!("1\n{wanted}\n"), "{code}");
    }
    // A story's own condition can say where to begin, and so can a relation
    let own = "The pit is an entity\npit's favourites is [Spot, Fido]\n\
        def (x) is favoured = @begin-from(@contains(pit's favourites, x), x, 1, pit's favourites)\n\
        admired relates many entities to many dogs\nto admire means admired\npit's admired is [Spot, Rex]\n";
    for (code, wanted) in [
        ("say all favoured dogs", "Spot and Fido"),
        ("say all dogs that are big and favoured", "Fido"),
        ("say all dogs that are favoured and in the kennel", "Spot"),
        ("say dogs where counted and the pit admires it\nsay tried", "Rex and Spot\n2"),
        ("say all counted dogs that are favoured\nsay tried", "Spot and Fido\n2"),
        ("say dogs where in containers", "Rex and Spot"),
        ("say all dogs in containers", "Rex and Spot"),
    ] {
        let counted = "tried is a number\ndef (x) is counted {\n  tried += 1\n  true\n}\n";
        assert_eq!(says(&format!("{ROOM}{start}{counted}{own}{code}")), format!("{wanted}\n"), "{code}");
    }
    // In play it is the latest to arrive first, however it is said
    let source = format!("{start}when typing \"fetch\", move Fido to the kennel\n\
        when typing \"list\", say \"[all dogs in the kennel]; [dogs that are in the kennel]; [dogs where big and in the kennel]\"");
    assert_eq!(play(&source, 1, &["fetch", "list"])[1], "Fido, Rex, and Spot; Fido, Rex, and Spot; Fido and Rex");
}

#[test]
fn it_is_still_the_outer_one_inside_a_description() {
    let start = "The attic is a room\nThe attic is up of the den\nThe cell is a room\nThe cell is down of the den\n\
        lit is an adjective\nlamp is a subclass of item\nThe brass lamp is a lamp in the den\nThe tin lamp is a lamp in the den\n\
        The old lamp is a lamp in the attic\nthe brass lamp is lit\nAda is a person in the attic\nBob is a person in the den\n\
        The red box is a container in the den\nThe iron key is a door-key in Bob\nthe red box's matching key is the iron key\n\
        The blue box is a container in the den\n";
    for (code, wanted) in [
        ("all rooms where there is a lamp in it", "den and attic"),
        ("all rooms where a lamp is in it", "den and attic"),
        ("all rooms where there is a lit lamp in it", "den"),
        ("all rooms where there is no lamp in it", "cell"),
        ("all rooms where every lamp in it is lit", "cell"),
        ("all rooms where someone in it has something", "den"),
        ("all rooms where count of (all lamps in it) > 1", "den"),
        // "Whose" makes "it" the lamp, as "where" does the room
        ("all rooms where there is a lamp whose location is it", "nothing"),
        ("rooms where there is a lamp in it", "den and attic"),
        ("all rooms where there is someone in it and there is a lit lamp in it", "den"),
        ("all containers where Bob has its matching key", "red box"),
        ("all rooms where there is someone in it who has something", "den"),
        // One inside another inside another: Bob and the player, for each room
        ("all rooms where count of (all people where there is a lit lamp in its location) is 2", "den, attic, and cell"),
    ] {
        assert_eq!(says(&format!("{ROOM}{start}say \"= [{code}]\"")), format!("= {wanted}\n"), "{code}");
    }
    // The same in play, and in a rule about something being done
    let source = format!("{start}when typing \"lamps\", say \"= [all rooms where there is a lamp in it]\"\n\
        when the player has taken a lamp and count of (all rooms where there is a lit lamp in it) > 0, say \"Still lit somewhere.\"");
    assert_eq!(play(&source, 1, &["lamps", "take tin lamp", "take brass lamp", "lamps"]), ["= den and attic", "Taken.\nStill lit somewhere.", "Taken.", "= attic"]);
}

#[test]
fn text_can_depend_on_something() {
    let start = "The den is a room\nplay begins here\ngold is 0\nlit is an adjective\nlamp is a subclass of item\nThe brass lamp is a lamp in the den\n";
    let wealth = "\"[if gold > 3]Rich[else if gold > 0]Getting by[else]Broke[end if].\"";
    // It is tested when it is said, and not when it is written
    assert_eq!(says(&format!("{start}wealth is {wealth}\nsay wealth\ngold is 2\nsay wealth\ngold is 5\nsay wealth")), "Broke.\nGetting by.\nRich.\n");
    for (text, wanted) in [
        ("a[if gold > 3]b[end if]c", "ac"),
        ("a[if gold is 0]b[end if]c", "abc"),
        ("= [if the brass lamp is lit]lit[else]dark[end if]", "= dark"),
        ("= [if there are some lit lamps]some[else]none[end if]", "= none"),
        ("= [if gold is 0 and the brass lamp is not lit]both[end if]", "= both"),
        // One inside another, and with the rest of what can be in text
        ("= [if gold is 0][if the brass lamp is lit]x[else][gold], [one of]sadly[or]still[stopping][end if][else]y[end if]!", "= 0, sadly!"),
        ("[one of]= [if gold is 0]a[else]b[end if][or]c[stopping]", "= a"),
    ] {
        assert_eq!(says(&format!("{start}say \"{text}\"")), format!("{wanted}\n"), "{text}");
    }
    let source = format!("{start}the brass lamp's description is \"It is [if it is lit]shining[else]dull[end if].\"\nwhen typing \"light\" {{\n  the brass lamp is lit\n  say \"Lit.\"\n}}");
    assert_eq!(play(&source, 1, &["x brass lamp", "light", "x brass lamp"]), ["It is dull.", "Lit.", "It is shining."]);
    assert!(error(&format!("{start}say \"[if gold is 0]yes\"")).contains("Expected [end, or [else]"));
    assert!(error(&format!("{start}say \"yes[end if]\"")).contains("can't read this from \"[end if]"));
}

#[test]
fn elif_is_else_if() {
    for (code, wanted) in [
        ("if n is 1, say \"a\" elif n is 2, say \"b\" elif n is 3, say \"c\" else say \"d\"", "a b c d"),
        ("if n is 1 {say \"a\"} elif n is 2 {say \"b\"} elif n is 3 {say \"c\"} else {say \"d\"}", "a b c d"),
        ("if n is 1, say \"a\" else if n is 2, say \"b\" elif n is 3, say \"c\" else say \"d\"", "a b c d"),
        ("if n is 1, say \"a\" elif n is 2, say \"b\"", "a b"),
        ("say \"[if n is 1, \"a\" elif n is 2, \"b\" else \"c\"]\"", "a b c c"),
        ("say \"[if n is 1]a[elif n is 2]b[else if n is 3]c[else]d[end if]\"", "a b c d"),
        ("say \"[if n is 1]a[elif n is 2]b[elif n is 3]c[end if].\"", "a. b. c. ."),
        ("say (if n is 1 {\"a\"} elif n is 2 {\"b\"} else {\"c\"})", "a b c c"),
    ] {
        let said = says(&format!("for each n in 1 to 4 {{\n  {code}\n}}")).to_lowercase();
        assert_eq!(said.split_whitespace().collect::<Vec<_>>().join(" "), wanted, "{code}");
    }
    // Only as many are tested as have to be, and each can return
    let source = "asked is 0\ndef noting (x) {\n  asked += 1\n  x\n}\n\
        def size of (n) {\n  if noting (n < 3) {\n    return \"small\"\n  } elif noting (n < 6) {\n    return \"middling\"\n  } elif noting (n < 9), return \"big\"\n  \"huge\"\n}\n\
        say \"[size of 1] [asked], [size of 4] [asked], [size of 7] [asked], [size of 10] [asked]\"";
    assert_eq!(says(source), "Small 1, middling 3, big 6, huge 9\n");
    // A name that a test gives is for what follows it
    let source = format!("{ROOM}lit is an adjective\nlamp is a subclass of item\nThe tin lamp is a lamp in the den\nthe tin lamp is lit\n\
        if there is a lamp (called one) that is not lit, say \"[one] is out\"\nelif there is a lamp (called one) that is lit, say \"[one] is lit\"");
    assert_eq!(says(&source), "Tin lamp is lit\n");
    assert!(error("elif true, say 1").contains("can't read this from \"elif"));
}

#[test]
fn else_can_begin_a_line() {
    for code in [
        "if n is 1 {\n  say \"a\"\n}\nelif n is 2 {\n  say \"b\"\n}\nelse {\n  say \"c\"\n}",
        "if n is 1 {\n  say \"a\"\n}\nelse if n is 2 {\n  say \"b\"\n}\nelse {\n  say \"c\"\n}",
        "if n is 1, say \"a\"\nelif n is 2, say \"b\"\nelse say \"c\"",
        "if n is 1, say \"a\" // one\n\n  // and two\n\n  ELIF n is 2, say \"b\"   \n// the rest\n\telse say \"c\"",
        "if n is 1 {\n  if n is 2, say \"z\"\n  else say \"a\"\n}\nelse {\n  if n is 2, say \"b\"\n  else say \"c\"\n}",
        "say \"[if n is 1 {\"a\"}\n  elif n is 2 {\"b\"}\n  else {\"c\"}]\"",
    ] {
        // In a block, in a routine, and at the top level
        let says = |source: String| says(&source).to_lowercase();
        assert_eq!(says(format!("for each n in 1 to 3 {{\n{code}\n}}\nsay \"after\"")), "a\nb\nc\nafter\n", "{code}");
        assert_eq!(says(format!("def try (n) {{\n{code}\n}}\ntry 1\ntry 2\ntry 3")), "a\nb\nc\n", "{code}");
        assert_eq!(says(format!("n is 2\n{code}\nsay \"after\"")), "b\nafter\n", "{code}");
    }
    assert_eq!(says("def sign of (n) = if n < 0 {\"minus\"}\nelse {\"plus\"}\nsay sign of 3"), "plus\n");
    // Only the whole word does, and it has to have an if
    assert_eq!(says("elsewhere is 1\nif true, say 1\nelsewhere is 2\nsay elsewhere"), "1\n2\n");
    let stray = error("say 1\nsay 2\nelse say 3");
    assert!(stray.contains(":4: I can't read this from \"else say 3\""), "{stray}");
    // A mistake on one line isn't put down to the next
    let mistaken = error("if true, sya 1\nexamine is 5");
    assert!(mistaken.contains(":2: I can't read this from \"sya 1\""), "{mistaken}");
    let mistaken = error("if true {\n  say 1\n}\nelse {\n  sya 2\n}");
    assert!(mistaken.contains(":6: I can't read this from \"sya 2\""), "{mistaken}");
    // A story's own words can too
    let source = "def in continuing: otherwise\ndef at statement: if (test: question) (body: tail) otherwise (other: branch) = @if(test, body, other)\nif false, say 1\notherwise say 2";
    assert_eq!(says(source), "2\n");
}

/// Each way of asking for some of a class, with each condition, wherever it
/// can go. A gap in this grid is a gap in the grammar.
#[test]
fn every_way_of_asking_takes_every_condition() {
    let start = "The den is a room\nplay begins here\nThe attic is a room\nThe attic is up of the den\nlit is an adjective\nworth is a property of items\nan item's worth is 1\n\
        lamp is a subclass of item\nThe brass lamp is a lamp in the den\nThe tin lamp is a lamp in the den\nThe old lamp is a lamp in the attic\n\
        the brass lamp is lit\nthe brass lamp's worth is 5\n";
    let (all, den, one) = ("brass lamp, tin lamp, and old lamp", "brass lamp and tin lamp", "brass lamp");
    let conditions = [
        ("", "", all),
        ("lit ", "", one),
        ("", " in the den", den),
        ("", " whose worth > 3", one),
        ("", " whose worth > 3 and lit", one),
        ("", " in the den whose worth > 3", one),
        ("", " where lit", one),
        ("", " in the den where lit", one),
        ("", " that is lit", one),
        ("", " in the den that is lit", one),
        ("", " whose name contains \"a\"", all),
        ("", " in the den whose name contains \"a\"", den),
        ("", " for which it is lit", one),
        ("", " in the den for which worth > 3", one),
        ("", " for which worth > 3 and in the den", one),
        ("", " with worth 5", one),
        ("", " with worth 5 in the den", one),
    ];
    let mut source = start.to_string();
    let mut wanted = String::new();
    for (before, after, items) in conditions {
        for (words, takes_list) in [("all # lamps", true), ("each # lamp", true), ("every # lamp", true), ("some # lamps", true), ("first of # lamps", false), ("count of # lamps", false)] {
            let code = words.replace("# ", before) + after;
            let answer = match (words, takes_list) {
                (_, true) => items.to_string(),
                ("first of # lamps", _) => one.to_string(),
                _ => if items == all { "3" } else if items == den { "2" } else { "1" }.to_string(),
            };
            source += &format!("compile {{\n  let x be {code}\n  say \"{} = [x]\"\n}}\nsay \"= [{code}]\"\n", code.replace('"', "'"));
            wanted += &format!("{} = {answer}\n= {answer}\n", code.replace('"', "'"));
        }
        // Whichever is picked, it is one of those that fit
        for words in ["a random # lamp", "some random # lamp", "random item of # lamps"] {
            let code = words.replace("# ", before) + after;
            source += &format!("compile {{\n  let x be {code}\n  let fits be all {before}lamps{after}\n  if fits contains x {{say \"{}: yes\"}} else {{say \"no, [x]\"}}\n}}\n", code.replace('"', "'"));
            wanted += &format!("{}: yes\n", code.replace('"', "'"));
        }
    }
    let said = says(&source);
    for (said, wanted) in said.lines().zip(wanted.lines()) {
        assert_eq!(said, wanted);
    }
    assert_eq!(said.lines().count(), wanted.lines().count());
    // About each of them, and not about a list
    for (test, holds) in [("each lamp in the den is lit", false), ("every lamp whose worth > 3 is lit", true), ("some lamp in the den is lit", true), ("some lamps in the attic are lit", false), ("there are some lamps", true)] {
        assert_eq!(says(&format!("{start}if {test} {{say \"yes\"}} else {{say \"no\"}}")), if holds { "yes\n" } else { "no\n" }, "{test}");
    }
    // "Some" is one or more, but asking if there are any is fine
    assert!(error(&format!("{start}say \"[some lamps whose worth > 9]\"")).contains("some means at least one"));
    assert_eq!(says(&format!("{start}if some lamp whose worth > 9 is lit {{say \"yes\"}} else {{say \"no\"}}")), "no\n");
    // A thing's name can begin with "some"
    assert_eq!(says(&format!("{start}Some milk is an item in the den\nsay \"= [some milk]\"")), "= milk\n");
}

/// Lamps and vases in two rooms, and two gates that each have a key. The
/// player has the north gate's.
const LISTS: &str = "The den is a room\nplay begins here\nThe attic is a room\nThe attic is up of the den\nlit is an adjective\ntrapped is an adjective\n\
    worth is a property of items\nan item's worth is 1\nlamp is a subclass of item\nvase is a subclass of item\ngate is a subclass of item\n\
    The brass lamp is a lamp in the den\nThe tin lamp is a lamp in the den\nThe old lamp is a lamp in the attic\nThe blue vase is a vase in the den\n\
    The glass vase is a vase in the attic\nthe brass lamp is lit\nthe brass lamp's worth is 5\nthe old lamp's worth is 3\nthe blue vase's worth is 10\n\
    matching is a property of gates\nThe iron key is an item in the den\nThe bone key is an item in the attic\nThe north gate is a gate in the den\n\
    The south gate is a gate in the den\nthe north gate's matching is the iron key\nthe south gate's matching is the bone key\nthe iron key is in player\n\
    def at comparison: (x) holds the key = its matching is in x\nBob is a person in the den\nAnn is a person in the attic\nAnn is lit\nL is a list\nL is [3, 1, 2]\n";

/// What each piece of code comes to, all in one story of `LISTS`.
fn each_is(cases: &[(&str, &str)]) {
    let lines: String = cases.iter().map(|(code, _)| format!("say \"= [{code}]\"\n")).collect();
    let said = says(&format!("{LISTS}{lines}"));
    for (said, (code, wanted)) in said.lines().zip(cases) {
        assert_eq!(said, format!("= {wanted}"), "{code}");
    }
    assert_eq!(said.lines().count(), cases.len());
}

/// The same for conditions.
fn each_holds(cases: &[(&str, bool)]) {
    let lines: String = cases.iter().map(|(code, _)| format!("if {code} {{say \"yes\"}} else {{say \"no\"}}\n")).collect();
    let said = says(&format!("{LISTS}{lines}"));
    for (said, (code, wanted)) in said.lines().zip(cases) {
        assert_eq!(said == "yes", *wanted, "{code}");
    }
    assert_eq!(said.lines().count(), cases.len());
}

#[test]
fn for_which_takes_any_condition() {
    each_is(&[
        ("all gates for which the player holds the key", "north gate"),
        // These mean the same, odd as some of them sound
        ("all gates whose the player holds the key", "north gate"),
        ("all gates where the player holds the key", "north gate"),
        ("some random gate for which the player holds the key", "north gate"),
        ("a random gate for which Bob holds the key or the player holds the key", "north gate"),
        ("lamps for which it is lit", "brass lamp"),
        ("L for which it > 1", "3 and 2"),
        ("all rooms for which there is a lit lamp in it", "den"),
    ]);
    each_holds(&[
        ("there is a gate for which the player holds the key", true),
        ("there is a gate for which Bob holds the key", false),
        ("there is no gate for which Bob holds the key", true),
        ("every gate for which the player holds the key is trapped", false),
        ("the brass lamp is a lamp for which worth > 3", true),
        ("the tin lamp is a lamp for which worth > 3", false),
    ]);
    // It ends where the fact about each of them begins
    for statement in ["each gate for which the player holds the key is trapped", "(some random gate for which the player holds the key).trapped = true"] {
        assert_eq!(says(&format!("{LISTS}{statement}\nsay all trapped gates")), "north gate\n", "{statement}");
    }
}

#[test]
fn a_condition_goes_on_only_about_the_same_thing() {
    each_holds(&[
        // Bob isn't lit, Ann is, and neither is anything to do with a lamp
        ("there is a lamp whose worth > 3 and Bob is lit", false),
        ("there is a lamp whose worth > 3 and Ann is lit", true),
        ("there is a lamp whose worth > 9 and Ann is lit", false),
        ("there is a lamp whose worth > 9 or Ann is lit", true),
        ("count of lamps whose worth > 2 is 2 and Ann is lit", true),
        ("there are lamps and Bob is lit", false),
        // These are about the lamp
        ("there is a lamp whose worth > 3 and lit", true),
        ("there is a lamp whose worth < 3 and lit", false),
        ("there is a lamp whose worth < 3 and worth > 3", false),
        ("there is a lamp whose worth > 2 and in the attic", true),
        ("there is a lamp that is lit and in the attic", false),
    ]);
    each_is(&[
        ("all lamps where it is lit and someone is in its location", "brass lamp"),
        ("all lamps where worth > 2 and its location is the attic", "old lamp"),
        ("all lamps where lit or in the attic", "brass lamp and old lamp"),
        // Even if only a routine it uses says so
        ("all gates where it is in the den and the player holds the key", "north gate"),
        ("all lamps where it is in a room (called r) and r is the attic", "old lamp"),
        // In brackets, anything can, and what is short for something about
        // the item still is
        ("all lamps where (lit and Bob is lit)", "nothing"),
        ("all lamps where (lit and Ann is lit)", "brass lamp"),
        ("all lamps where (Ann is lit and worth > 2)", "brass lamp and old lamp"),
        ("all lamps where (lit or in the attic) and worth > 3", "brass lamp"),
        ("all lamps where not (lit or in the attic)", "tin lamp"),
        ("L where (it + 1) > 2", "3 and 2"),
        ("all lamps where {worth > 3}", "brass lamp"),
    ]);
}

#[test]
fn several_kinds_can_be_in_one_list() {
    each_is(&[
        ("all lamps and vases", "brass lamp, tin lamp, old lamp, blue vase, and glass vase"),
        ("all lamps or vases", "brass lamp, tin lamp, old lamp, blue vase, and glass vase"),
        ("count of lamps and vases in the den", "3"),
        // An adjective is for its own word, and what comes after is for all
        ("all lit lamps and vases in the den", "brass lamp and blue vase"),
        ("all lamps and vases whose worth > 3", "brass lamp and blue vase"),
        ("all lamps, vases and gates in the den", "brass lamp, tin lamp, blue vase, north gate, and south gate"),
        ("all lamps, vases, and gates in the den", "brass lamp, tin lamp, blue vase, north gate, and south gate"),
        ("a random lamp or vase whose worth > 9", "blue vase"),
    ]);
    assert_eq!(says(&format!("{LISTS}for each lamp and vase in the attic, say it")), "old lamp\nglass vase\n");
}

#[test]
fn what_is_random_in_a_condition_is_picked_once() {
    let dice = "rolls is a number\ndef dice {\n  rolls += 1\n  a random number from 1 to 1000\n}\nN is a list\nN is [1 to 40]\n";
    // How many times it is asked for
    for (code, wanted) in [
        ("let x be N where it > dice", 1),
        ("let x be all lamps whose worth > dice", 1),
        ("let x be the lamp whose worth is (dice + dice) and worth is 3 or worth is 3", 2),
        ("let x be count of N where it > dice", 1),
        ("let x be all lamps with worth 3 whose worth < dice", 1),
        ("let x be all lamps for which there is a vase whose worth > dice", 1),
        ("if there is a lamp whose worth > dice, say \"\"", 1),
        ("if every lamp whose worth > dice is lit, say \"\"", 1),
        ("if a lamp whose worth > dice is lit, say \"\"", 1),
        ("if no lamp whose worth > dice is lit, say \"\"", 1),
        // In braces it is for each of them
        ("let x be N where it > {dice}", 40),
        ("let x be all lamps whose worth > {dice}", 3),
        ("let x be all lamps where worth > 0 and {dice} > 0", 3),
        ("let x be all lamps where worth > 0 and {dice > 0}", 3),
        ("let x be N where {dice > 0}", 40),
        ("let x be N where {dice} is 0", 40),
        ("let x be all lamps where worth > 0 and {dice} is not 0", 3),
        // As it is if it has to do with the item
        ("def more than (n) = n + dice\nlet x be N where 50 > more than it", 40),
    ] {
        let (defs, code) = code.rsplit_once('\n').unwrap_or(("", code));
        assert_eq!(says(&format!("{LISTS}{dice}{defs}\ncompile {{\n  {code}\n  say \"= [rolls]\"\n}}")).trim(), format!("= {wanted}"), "{code}");
    }
    // What comes of the code is what is compared, and not the code itself
    assert_eq!(says("say [1, 2] where {3 - it} is 1\nsay [1, 2] where {3 - it} is not 1\nf is {5}\nif f is nothing, say \"no\""), "2\n1\n");
    // So all of them are in the same place
    let places = "for each n in 1 to 20 {\n  let some lamps be all lamps in a random room\n  unless count of some lamps is 1 or count of some lamps is 2, say \"[some lamps]\"\n}";
    assert_eq!(says(&format!("{LISTS}compile {{\n{places}\n}}")), "");
    // And what is added to is what is changed
    for (change, total) in [("a random lamp's worth += 7", 607), ("a random lamp's worth -= 7", 593), ("(a random lit lamp).worth += 1", 601)] {
        let worths = "the tin lamp's worth is 100\nthe brass lamp's worth is 200\nthe old lamp's worth is 300";
        assert_eq!(says(&format!("{LISTS}{worths}\n{change}\nsay total worth of lamps")), format!("{total}\n"), "{change}");
    }
}

#[test]
fn conditions_and_places_can_be_joined_any_way() {
    let all_of = |cases: &[(&str, &str)]| {
        let lines: String = cases.iter().map(|(code, _)| format!("say {code}\n")).collect();
        let said = says(&format!("{LISTS}{lines}"));
        for (said, (code, wanted)) in said.lines().zip(cases) {
            assert_eq!(said, *wanted, "{code}");
        }
        assert_eq!(said.lines().count(), cases.len());
    };
    all_of(&[
        ("all people in the den or the attic", "player, Bob, and Ann"),
        ("all lamps in the den and the attic", "brass lamp, tin lamp, and old lamp"),
        ("all lamps in the den and lit", "brass lamp"),
        ("all lamps in the attic or lit", "brass lamp and old lamp"),
        ("all lamps with worth 5 and lit", "brass lamp"),
        ("all lamps that are lit and whose worth > 3", "brass lamp"),
        ("all lamps that are lit or that are in the attic", "brass lamp and old lamp"),
        ("all lamps whose worth > 1 whose worth < 4", "old lamp"),
        ("all lamps except the brass lamp", "tin lamp and old lamp"),
        ("all lamps not in the den", "old lamp"),
        ("the vase with the highest worth in the attic", "glass vase"),
        ("the first lamp in the den", "brass lamp"),
        ("the last lamp", "old lamp"),
        ("lamps sorted by worth", "tin lamp, old lamp, and brass lamp"),
        ("all lamps in the den sorted by worth", "tin lamp and brass lamp"),
        ("total of L where it > 1", "5"),
        ("highest of L where it < 3", "2"),
        ("a random item of L where it > 2", "3"),
        ("some random item of all lamps in the attic", "old lamp"),
        ("each lamp's worth", "5, 1, and 3"),
    ]);
    for (statement, code, wanted) in [
        ("each lamp's worth is 4", "every worth of lamps", "4, 4, and 4"),
        ("every lamp and vase in the attic is trapped", "all trapped items", "old lamp and glass vase"),
        ("the lamp with the highest worth is trapped", "all trapped items", "brass lamp"),
        ("(the lamp in the attic)'s worth += 5", "every worth of lamps", "5, 1, and 8"),
    ] {
        assert_eq!(says(&format!("{LISTS}{statement}\nsay {code}")), format!("{wanted}\n"), "{statement}");
    }
}

#[test]
fn something_can_be_any_of_several() {
    each_holds(&[
        ("the brass lamp's worth is 5 or 3", true),
        // This was always true, as 3 is
        ("the tin lamp's worth is 5 or 3", false),
        ("the tin lamp's worth = 5 or 3", false),
        ("4 is 1 or 2 or 4", true),
        ("4 is 1 or 2 or 3 or 5", false),
        ("\"b\" is \"a\" or \"b\"", true),
        ("the tin lamp's worth is not 5 or 3", true),
        ("the brass lamp's worth is not 5 or 3", false),
        ("Bob's location is the attic or the den", true),
        ("the brass lamp is in the attic or the den", true),
        ("Bob is in the attic or the player", false),
        ("the brass lamp's worth is 5 or 3 and Ann is lit", true),
        ("the brass lamp's worth is 5 or 3 and Bob is lit", false),
        // Each side of these is a condition
        ("the tin lamp's worth is 5 or the brass lamp is lit", true),
        ("the tin lamp's worth is 5 or the tin lamp is lit", false),
        ("the tin lamp's worth is 5 or true", true),
        ("the brass lamp is lit or trapped", true),
    ]);
    each_is(&[
        ("all lamps whose worth is 5 or 3", "brass lamp and old lamp"),
        ("all lamps for which worth is not 5 or 3", "tin lamp"),
        ("all lamps with worth 5 or 3", "brass lamp and old lamp"),
        ("all lamps for which worth is 5 or 3 and lit", "brass lamp"),
        ("all lamps for which worth is 5 or lit", "brass lamp"),
        ("L where it is 1 or 3", "3 and 1"),
    ]);
    // A comma ends the "if", so this is a mistake and not a wrong answer
    assert!(error("if 4 is 1, 2 or 3, say \"yes\"").contains("can't read this"));
    assert_eq!(says("flag is true\nif 1 is 2 or flag, say \"yes\"\nfor each x in [1 to 5], if x is 2 or 4, say x"), "yes\n2\n4\n");
}

#[test]
fn several_can_be_picked_counted_and_moved() {
    each_is(&[
        ("count of 2 random lamps", "2"),
        ("3 random lamps sorted by worth", "tin lamp, old lamp, and brass lamp"),
        ("1 random lit lamp", "brass lamp"),
        ("count of 0 random lamps", "0"),
        ("(3 random items of L) sorted", "1, 2, and 3"),
        ("2 random lamps in the den sorted by worth", "tin lamp and brass lamp"),
        ("all rooms for which there are 2 lamps in it", "den"),
    ]);
    each_holds(&[
        ("there are 3 lamps", true),
        ("there are 2 lamps", false),
        ("there are not 2 lamps", true),
        ("there is 1 lit lamp", true),
        ("there are 0 trapped lamps", true),
        ("there are 2 lamps in the den and Bob is in the den", true),
        ("there are exactly 2 lamps in the den", true),
        ("there are at least 3 lamps", true),
        ("there are at least 4 lamps", false),
        ("there are at most 2 lamps", false),
        ("there are at most 3 lamps", true),
        ("there are more than 3 lamps", false),
        ("there are more than 2 lamps", true),
        ("there are fewer than 3 lamps", false),
        ("there are fewer than 4 lamps", true),
    ]);
    let wrong = error(&format!("{LISTS}say 4 random lamps\n"));
    assert!(wrong.contains("this needs 4 to pick at random, and there are only 3 that fit"), "{wrong}");
    for (code, wanted) in [
        ("move all lamps to the attic", "brass lamp, tin lamp, and old lamp"),
        ("move [brass lamp, tin lamp] to the attic", "brass lamp, tin lamp, and old lamp"),
        ("move the brass lamp to the attic", "brass lamp and old lamp"),
        ("move all trapped lamps to the attic", "old lamp"),
        ("remove all lamps in the attic from play", "nothing"),
        ("compile {\nlet n be 2\nmove n random lamps in the den to the attic\nif there are n lamps, say \"no\"\n}", "brass lamp, tin lamp, and old lamp"),
    ] {
        let said = says(&format!("{LISTS}{code}\nsay \"[all lamps in the attic]\""));
        assert_eq!(said.trim_start().to_lowercase(), format!("{wanted}\n"), "{code}");
    }
}

#[test]
fn return_ends_the_routine_it_is_written_in() {
    let routines = "def first over (n) in (items) {\n  for each x in items {\n    if x > n, return x\n  }\n  \"none\"\n}\n\
        def size of (n) {\n  if n < 3 {\n    return \"small\"\n  } else if n < 6 {\n    return \"middling\"\n  }\n  \"big\"\n}\n\
        def pair (items) {\n  each of items as x, @list(x, first over x in items)\n}\n\
        def factorial of (n) {\n  if n < 2, return 1\n  return n * factorial of (n - 1)\n}\n\
        def deep (n) {\n  repeat 3 times {\n    for each y in 1 to 5 {\n      while true {\n        if y > n {\n          unless n is 9, return y\n        }\n        return \"soon\"\n      }\n    }\n  }\n}\n\
        def one line = return 5\n\
        def both (a) and (b) {\n  return a is 1 and b is 2\n}\n\
        def quiet {\n  say \"a\"\n  if true, return\n  say \"b\"\n}\n";
    for (code, wanted) in [
        ("first over 3 in [1, 5, 9]", "5"),
        ("first over 30 in [1, 5, 9]", "none"),
        ("[size of 1, size of 4, size of 8]", "small, middling, and big"),
        // Only the inner one ends, each time
        ("pair [1, 5, 9]", "1 and 5, 5 and 9, and 9 and none"),
        ("factorial of 5", "120"),
        ("deep 0", "1"),
        ("deep 2", "soon"),
        ("one line + 1", "6"),
        ("[both 1 and 2, both 1 and 3]", "true and false"),
    ] {
        assert_eq!(says(&format!("{routines}say {code}")), format!("{wanted}\n"), "{code}");
    }
    assert_eq!(says(&format!("{routines}quiet\nsay \"c\"")), "a\nc\n");
    // One that a block is given is still for where the block was written,
    // even through a routine with a return of its own
    let given = "def at statement: twice (code: tail) {\n  @run(code)\n  @run(code)\n  return 7\n}\ndef use it {\n  twice {return 3}\n  4\n}\n";
    assert_eq!(says(&format!("{given}say use it")), "3\n");
    // One kept until that is over has nowhere to go
    let kept = "later is a variable\ndef keep {\n  later is {return 3}\n  1\n}\ndef other {\n  @run(later)\n  return 2\n}\nkeep\n";
    assert!(error(&format!("{kept}say other")).contains("over already"));
    assert!(error("return 5").contains("nothing to return from"));
    assert!(error("for each x in [1], return x").contains("nothing to return from"));
}

#[test]
fn return_ends_only_its_own_rule() {
    let source = "The cup is an item in the den\nThe rag is an item in the den\nlit is an adjective\ntries is a number\n\
        after taking something {\n  tries += 1\n  if noun is the cup, return\n  say \"Not the cup.\"\n}\n\
        after taking something, say \"Taken all the same.\"\n\
        when the cup becomes lit {\n  if tries > 0, return\n  say \"It shines.\"\n}\n\
        every turn {\n  if tries is 1, return\n  say \"Tick.\"\n}\n\
        when typing \"light [x: visible]\" {\n  if x is the rag {\n    say \"No.\"\n    return\n  }\n  x is lit\n  say \"Lit.\"\n}\n";
    let said = play(source, 1, &["light rag", "light cup", "take cup", "take rag"]);
    assert_eq!(said[0], "No.\nTick.");
    assert_eq!(said[1], "It shines.\nLit.\nTick.");
    assert!(!said[2].contains("Not the cup.") && said[2].contains("Taken all the same.") && !said[2].contains("Tick."), "{}", said[2]);
    assert!(said[3].contains("Not the cup.") && said[3].contains("Tick."), "{}", said[3]);
    // One in a def in a block is for that, and not for what is around it
    let inner = "def make {\n  def the answer {\n    if true, return 42\n    0\n  }\n  1\n}\n";
    assert_eq!(play(&format!("{inner}when typing \"make\" {{\n  say \"[make]\"\n  say \"done\"\n}}\n"), 1, &["make"]), ["1\ndone"]);
}

#[test]
fn what_is_returned_says_what_a_routine_gives() {
    let routines = "def pick (n) {\n  if n is 1, return all lit lamps\n  all lamps\n}\ndef odd (n) {\n  if n is 1, return the brass lamp\n  all lamps\n}\n";
    assert_eq!(says(&format!("{LISTS}{routines}say a random item of (pick 1)\nsay (pick 2) where worth > 4\nsay count of (odd 2)")), "brass lamp\nbrass lamp\n3\n");
    // Neither way gives a list
    let both = "def one (n) {\n  if n is 1, return the brass lamp\n  the tin lamp\n}\n";
    assert!(error(&format!("{LISTS}{both}say (one 1) where lit")).contains("needs a list"));
}

#[test]
fn a_name_that_let_makes_goes_before_a_routine() {
    assert_eq!(says("def roll = 4\nsay roll\ncompile {\n  let roll be 5\n  say roll\n}\nsay roll"), "4\n5\n4\n");
    // The library has a "let roll" of its own
    assert_eq!(says(&format!("{ROOM}def roll = 4\nsay roll")), "4\n");
    // One that could be read in two ways says so, and not that the next
    // line can't use it
    let message = error("compile {\n  let n be 1\n  let x be if n is 0, if n is 1, 2 else 3\n  say x\n}");
    assert!(message.contains("could mean more than one thing"), "{message}");
}

#[test]
fn a_list_can_be_asked_for_by_what_is_in_it() {
    each_holds(&[
        ("there are lamps", true),
        ("there are lit lamps", true),
        ("there are lit lamps in the attic", false),
        ("there are no lamps in the attic", false),
        ("there is a lamp with worth 3", true),
        ("there is a lamp with worth 4", false),
        ("the lamp in the attic is lit", false),
    ]);
    each_is(&[
        ("(the lamp in the attic)'s worth", "3"),
        ("the lamp with the highest worth", "brass lamp"),
        ("the lamp in the den with the lowest worth", "tin lamp"),
        ("all items in the den with the highest worth", "blue vase"),
        ("all of L", "3, 1, and 2"),
        ("some of L", "3, 1, and 2"),
        ("each of L where it > 1", "3 and 2"),
        ("a random item of L where it > 2", "3"),
    ]);
    assert_eq!(says(&format!("{LISTS}the lamp in the attic is lit\nsay all lit lamps")), "brass lamp and old lamp\n");
    assert_eq!(says(&format!("{LISTS}compile {{\n  let k be lamp\n  say all of k\n}}")), "brass lamp, tin lamp, and old lamp\n");
    // There has to be one, and no more
    assert!(error(&format!("{LISTS}say the lamp in the den")).contains("these all fit: brass lamp and tin lamp"));
    assert!(error(&format!("{LISTS}say the trapped lamp")).contains("the means there is one"));
    assert!(error(&format!("{LISTS}L is []\nsay some of L")).contains("some means at least one"));
}

#[test]
fn one_thing_a_list_and_a_truth_are_told_apart() {
    let start = format!(
        "{ROOM}lit is an adjective\nworth is a property of items\nlamp is a subclass of item\nThe brass lamp is a lamp in the den\nThe tin lamp is a lamp in the den\n\
        the brass lamp's worth is 5\nthe tin lamp's worth is 1\ndef twice (x: list) = x joined to x\ndef label (x: object) = \"<[x]>\"\n\
        def the dearest = all lamps whose worth > 3\n"
    );
    for (code, wanted) in [
        // The lamps are narrowed, and not the one that is picked
        ("a random lamp whose worth > 3", "brass lamp"),
        ("label a random lamp whose worth > 3", "<brass lamp>"),
        ("some random lamp in the den whose name contains \"r\"", "brass lamp"),
        ("a random lamp in the den whose worth > 3", "brass lamp"),
        ("twice the dearest", "brass lamp and brass lamp"),
        // What a routine gives is known from what it means
        ("the dearest where lit", "nothing"),
        ("count of the dearest + 1", "2"),
    ] {
        assert_eq!(says(&format!("{start}say \"= [{code}]\"")), format!("= {wanted}\n"), "{code}");
    }
    assert_eq!(says(&format!("{start}if a random lamp whose worth > 3 is lit {{say \"yes\"}} else {{say \"no\"}}")), "no\n");
    assert_eq!(says(&format!("{start}a random lamp whose worth > 3 is lit\nsay \"= [all lit lamps]\"")), "= brass lamp\n");
    // What could be anything is never refused
    assert_eq!(says(&format!("{start}def same (x) = x\nsay \"= [twice (same all lamps)]\"")), "= brass lamp, tin lamp, brass lamp, and tin lamp\n");
    for (code, wanted) in [
        ("say twice (the brass lamp)", "twice (x: list) needs a list for \"x\", and that is an object"),
        ("say label (all lamps)", "label (x: object) needs an object for \"x\", and that is a list"),
        ("say (the brass lamp) where lit", "needs a list for \"items\", and that is an object"),
        ("if the dearest > 3, say 1", "(x) > (y) needs a number or text for \"x\", and that is a list"),
        ("if the brass lamp > 3, say 1", "(x) > (y) needs a number or text for \"x\", and that is an object"),
        ("if the brass lamp's lit > 3, say 1", "(x) > (y) needs a number or text for \"x\", and that is something true or false"),
    ] {
        let told = error(&format!("{start}{code}"));
        assert!(told.contains(wanted), "{code}: {told}");
    }
}

#[test]
fn lists_are_narrowed_without_it() {
    let start = "card is a subclass of item
flipped is an adjective of cards
worth is a property of cards
The ace is a card in the den
The king is a card in the den
The mat is an item in the den
the ace is flipped
the ace's worth is 1
the king's worth is 10
limit is 3
";
    for (list, wanted) in [
        ("contents of den where flipped", "ace"),
        ("contents of den where not flipped and it is not player", "king and mat"),
        ("cards where flipped", "ace"),
        ("cards where it is flipped", "ace"),
        ("cards where worth is 10", "king"),
        ("cards where worth > limit", "king"),
        ("cards that are flipped", "ace"),
        ("cards that are not flipped", "king"),
        ("cards that are flipped or worth > 3", "ace and king"),
        ("cards that are visible and not flipped", "king"),
        ("cards that are in the den", "ace and king"),
        ("cards whose worth > 3", "king"),
        ("all cards whose worth > 3", "king"),
        ("cards whose worth > 3 and worth < 5", "nothing"),
        ("all cards", "ace and king"),
        ("all flipped cards", "ace"),
        ("all visible flipped cards", "ace"),
        ("[1, 5, 9] where it > 3 and it < 9", "5"),
        ("[1, 5, 9] where not it > 3", "1"),
        ("[1, 5, 9] where it is 1 or it > 5", "1 and 9"),
    ] {
        assert_eq!(says(&format!("{ROOM}{start}say {list}")), format!("{wanted}\n"), "{list}");
    }
}

#[test]
fn the_small_library_has_things_and_actions() {
    let source = "use ministdlib.cai
card is a subclass of item
flipped is an adjective of cards
The red ace is a card
The black ace is a card
Dealer is a person
flipping is an action of person
when someone tries to flip and noun is flipped, refuse player \"[The noun is] face up.\"
when someone flips, noun is flipped
when someone has flipped, report \"You flip [the noun].\" or \"[The actor] flips [the noun].\"
when the player has flipped the black ace, Dealer flips a random card that is not flipped
when something (called x) becomes flipped, say \"([The x].)\"
each turn if every card is done, player.win
def every card is done = (all instances of card where it is not flipped) is empty
when typing \"flip [c: each visible]\" {
  if c is a card, player.flip c else say \"Only cards.\"
}
";
    let shown = play_reading(source, &["flip ace", "red", "flip it", "undo", "undo", "flip dealer", "look", "flip black ace", "flip red ace"]);
    let wanted = ">flip ace
Which do you mean, the red ace or the black ace?
>red
(the red ace.)
You flip the red ace.
>flip it
The red ace is face up.
>undo
Undone.
>undo
Undone.
>flip dealer
Only cards.
>look
I don't understand that.
>flip black ace
(the black ace.)
You flip the black ace.
(the red ace.)
Dealer flips the red ace.
*** You have won ***
>flip red ace
The story is over. You can restart, undo or quit.
>(none)
";
    assert_eq!(shown, wanted);
}

#[test]
fn a_game_can_use_the_small_library() {
    let (answers, status) = with_stack(|| {
        let mut vm = Vm::default();
        let source = concat!(include_str!("../games/guess.cas"), "\nthe dice are fixed\n");
        vm.compile_text(source, "guess.cas").unwrap_or_else(|e| panic!("{}", e.join("\n")));
        assert!(vm.world.fixed_dice);
        // It has things, but nowhere for them to be
        assert!(vm.world.names.contains_key("player"));
        assert!(["location", "contents", "room", "north"].iter().all(|name| !vm.world.names.contains_key(*name)));
        let (mut game, opening) = Game::start(from_file(vm.world), 1, "unused.sav".into());
        assert!(opening.starts_with("Guess the Number\nby CalmComputers\n"), "{opening}");
        let mut answers = vec![game.turn("look"), game.turn("0"), game.turn("101"), game.turn("undo")];
        let status = game.status();
        answers.extend((1..=100).map(|n| game.turn(&n.to_string())).take_while(|a| !a.contains("That's it")));
        assert!(answers.len() < 104);
        (answers, status)
    });
    assert_eq!(answers[..4], ["That isn't a number.\n", "Higher.\n", "Lower.\n", "Undone.\n"]);
    assert_eq!(status, "Guesses: 1");
}

#[test]
fn a_save_is_only_for_its_own_story() {
    let path = std::env::temp_dir().join(format!("ca-other-{}.sav", std::process::id()));
    let last = with_stack({
        let path = path.clone();
        move || {
            let start = |more: &str| Game::start(compile(&format!("{ROOM}{more}")).unwrap().0, 1, path.clone()).0;
            assert_eq!(start("").turn("save"), "Saved.\n");
            start("The cup is an item in the den").turn("restore")
        }
    });
    std::fs::remove_file(&path).unwrap();
    assert!(last.contains("another story"), "{last}");
}

#[test]
fn fixed_dice_fall_the_same_way() {
    let rolls = |more: &str, seed: u64| play(&format!("{more}when typing \"roll\", say a random number from 1 to 1000000"), seed, &["roll"]);
    assert_ne!(rolls("", 1), rolls("", 2));
    assert_eq!(rolls("the dice are fixed\n", 1), rolls("the dice are fixed\n", 2));
}

#[test]
fn things_need_no_rooms() {
    let source = "use kernel.cai\nuse objects.cai\ncard is a class\nface is a subclass of card\nsuit and worth are properties\nmarked is an adjective\na card's worth is 1\na face's worth is 10\nowner is a property\nhand is the inverse of owner\nBob is a card\nthe joker is a face\nthe joker is marked\ndef initialize (x) when x is a face = x's suit is \"none\"\ndef in root: #play-start {\n  let c be a new card with suit \"clubs\", worth 5\n  let k be a new face with name \"king\"\n  let cards be [c, k, the joker]\n  say \"[every worth of cards], [total worth of cards]\"\n  say @name(first of (cards sorted by worth))\n  say k's suit\n  if the joker is marked and k is not marked, say \"marked\"\n  if k is a card and c is not a face, say \"classes\"\n  c's owner is Bob\n  say count of Bob's hand\n  say count of all instances of face\n}";
    let said = with_stack(move || {
        let mut vm = Vm::default();
        vm.compile_text(&source, "test.cas").unwrap_or_else(|e| panic!("{}", e.join("\n")));
        assert!(!vm.world.names.contains_key("room"));
        Game::start(from_file(vm.world), 1, "unused.sav".into()).1
    });
    assert_eq!(said, "5, 10, and 10, 25\ncard\nnone\nmarked\nclasses\n1\n2\n");
}

#[test]
fn a_template_with_itself_in_it_is_a_mistake() {
    let message = error("sign is \"x\"\nsign is \"[sign]!\"\nsay sign");
    assert!(message.contains("went too deep"), "{message}");
    assert_eq!(says("sign is \"x\"\nsign is text of \"[sign]!\"\nsay sign"), "x!\n");
}

#[test]
fn an_action_answers_whether_it_worked() {
    let source = "The lamp is an item in the den\nThe rock is an item in the den\nthe rock is fixed\nnapping is an action of person\nwhen someone naps, stop\nwhen someone has taken, stop\ndef grab (x) = player.take x\nwhen typing \"go\" {\n  let first be grab lamp\n  let again be grab lamp\n  say \"[first] [again] [player.take rock] [player.nap] [player.drop lamp]\"\n}\nwhen typing \"both\", if player.take lamp and player.take rock {say \"yes\"} else {say \"no\"}\nwhen typing \"ask\", if the player takes the lamp {say \"yes\"} else {say \"no\"}\nwhen typing \"tell\" {\n  player.drop lamp\n  player.take lamp\n}";
    let said = play(source, 1, &["go", "both", "ask", "tell"]);
    // Being stopped once it is done makes no difference
    assert!(said[0].ends_with("True false false false true"), "{}", said[0]);
    assert!(said[1].ends_with("no"), "{}", said[1]);
    assert_eq!(said[2], "no");
    assert!(!said[3].contains("rue"), "{}", said[3]);
}

#[test]
fn text_can_be_taken_apart() {
    let source = "gold is 5\nsay characters of \"h\u{e9}[gold]\" joined by \"-\"\nsay \"<[characters of \"\" joined by \"x\"]>\"\nsay count of characters of \"\"\nsay \"<[empty list joined by \"x\"]>\"\nsay uppercase \"ab[gold]\u{e9}\"\nsay lowercase \"AB\u{c9}\"\nsay [\"a\", [1, 2], gold] joined by \"[gold]\"";
    assert_eq!(says(source), "h-\u{e9}-5\n<>\n0\n<>\nAB5\u{c9}\nab\u{e9}\na51 and 255\n");
    // What it is made from is rendered then, and not when it is said
    assert_eq!(says("gold is 5\nloud is uppercase \"x[gold]\"\ngold is 6\nsay loud"), "X5\n");
    assert!(error("say 5 joined by \"x\"").contains("list"));
}

#[test]
fn text_can_be_split_and_replaced() {
    // Between bars, so that empty pieces and spaces can be seen
    let pieces = |code: &str| says(&format!("gold is 5\nsay \"<[{code} joined by \"|\"]>\""));
    for (code, wanted) in [
        ("\"a, b, c\" split by \", \"", "<a|b|c>\n"),
        ("\",a,,b,\" split by \",\"", "<|a||b|>\n"),
        ("\"abc\" split by \"x\"", "<abc>\n"),
        ("\"h\u{e9}[gold]\" split by \"\"", "<h|\u{e9}|5>\n"),
        ("\"1[gold]2[gold]3\" split by gold", "<1|2|3>\n"),
    ] {
        assert_eq!(pieces(code), wanted, "{code}");
    }
    assert_eq!(says("say count of (\"\" split by \",\")\nsay count of (\"\" split by \"\")"), "1\n0\n");
    assert_eq!(says("for each word in \"one two\" split by \" \", say word"), "one\ntwo\n");

    let source = "gold is 5\nsay \"the cat sat\" with \"at\" as \"og\"\nsay \"aaa\" with \"aa\" as \"b\"\nsay \"[gold] coins\" with gold as (gold + 1)\nsay \"abc\" with \"\" as \"x\"\nsay \"abc\" with \"b\" as \"\"\nsay \"<[trimmed \"  a b [gold] \"]>\"";
    assert_eq!(says(source), "the cog sog\nba\n6 coins\nabc\nac\n<a b 5>\n");
}

#[test]
fn a_mistake_is_told_by_what_would_mend_it() {
    let start = "The den is a room\nThe lamp is an item in the den\ngold is 5\n";
    for (line, hint) in [
        ("if gold iz 5, say 1", "Did you mean \"is\"?"),
        ("if the lmap is in the den, say 1", "Did you mean \"lamp\"?"),
        ("when typing \"go\" {\n  sya 1\n  say 2\n}", "Did you mean \"say\"?"),
        // Each line of a block by itself, though there is another mistake
        ("when typing \"go\" {\n  sya 1\n  gold is\n}", "Did you mean \"say\"?"),
        // In a quote, and not the one that is wrong
        ("if \"lmap\" iz 5, say 1", "Did you mean \"is\"?"),
        ("if gold 5, say 1", "Expected is, or "),
        ("if gold is 5 say 1", "Expected a comma."),
        ("move lamp den", "Expected to."),
        ("gold is", "Expected a value."),
        ("say 1 +", "Expected a value."),
        ("wibble the wobble", "Expected a statement."),
        ("say \"a\" \"b\"", "Expected the end of the line, or "),
        ("when typing \"go\" {\n  say 1", "Expected }."),
    ] {
        let message = error(&format!("{start}{line}"));
        assert!(message.contains(hint), "{line}: {message}");
    }
}

#[test]
fn a_number_can_be_looked_for_in_text() {
    let source = "gold is 5\nfor each n in [\" 42 \", \"-7\", \"0\", \"1[gold]\", 8, \"ten\", \"\", \"4 2\", \"1.5\", \"99999999999999999999\"] {\n  let found be number from n\n  say if found is nothing {\"none\"} else {found + 1}\n}";
    assert_eq!(says(source), "43\n-6\n1\n16\n9\nnone\nnone\nnone\nnone\nnone\n");
    // This has the same words in it
    assert_eq!(says("say a random number from 3 to 3"), "3\n");
}

const CARDS: &str = "card is a subclass of entity\nsuit, rank and worth are properties of cards\nThe mat is an item\n";

#[test]
fn a_property_can_belong_to_a_class() {
    let message = error(&format!("{CARDS}the mat's suit is 4\nThe hall is a room\nthe hall is locked"));
    assert!(message.contains("test.cas:5: \"suit\" belongs to cards, and the mat isn't one"), "{message}");
    assert!(message.contains("test.cas:7: \"locked\" belongs to items, and the hall isn't one"), "{message}");
    // Subclasses have it, asking is always allowed, and so is saying not
    let source = "joker is a subclass of card\nJim is a joker\nJim's worth is 3\nthe mat's suit is nothing\nthe hall is a room\nthe hall is not locked\nsay \"[Jim's worth][mat's worth]\"\nsay all instances of entity where its worth is 3\nsay (a new card with worth 9)'s worth";
    assert_eq!(says(&format!("{CARDS}{source}")), "3\nJim\n9\n");
    // It can belong to two, and what comes first doesn't matter
    let source = "Pip is a coin\nPip's worth is 2\nThe ace is wild\nThe ace is a card\ncoin is a subclass of item\nworth is a property of coin\nwild is an adjective of card\nsay Pip's worth";
    assert_eq!(says(&format!("{CARDS}{source}")), "2\n");
    // Found in play, where it is only known then
    let source = format!("{CARDS}def price (x) = x's worth is 5\nwhen typing \"go\", price mat");
    assert!(play(&source, 1, &["go"])[0].contains("\"worth\" belongs to cards, and the mat isn't one"));
}

#[test]
fn a_class_can_be_named_by_its_plural() {
    let source = "The ace is a card\nperson-in-charge is a class\nthe plural of person-in-charge is people in charge\nAda is a person-in-charge\nsay \"[all instances of cards], [all instances of people in charge]\"\nif ace is a card and Ada is not in cards, say \"yes\"";
    assert_eq!(says(&format!("{CARDS}{source}")), "Ace, Ada\nyes\n");
    // Anything really called that comes first
    let source = "box is a subclass of item\nglass is a subclass of item\nThe glasses is an item\nboxes is 3\ndef cards = 8\ndef cards in (x) = 7\nsay \"[glasses] [boxes] [cards] [cards in mat]\"\ndef twice (items) = items * 2\nsay twice 2";
    let singular = CARDS.replace("of cards", "of card");
    assert_eq!(says(&format!("{singular}{source}")), "Glasses 3 8 7\n4\n");
    assert!(error(&format!("{CARDS}{source}")).contains("use its singular"));
}

#[test]
fn an_equals_sign_means_is() {
    let source = "gold=5\nThe lamp is an item\nthe lamp's weight = gold + 1\nsay the lamp's weight\nready = (gold = 5 and gold < 6)\nsay ready\n\
        if gold=5, say \"five\"\nif not gold = 6, say \"not six\"\nsay gold = 6\nsay gold\n\
        def bump {\n  let n be gold\n  n = n * 2\n  n\n}\nsay bump\n\
        def size of (n) = \"some\"\ndef size of (n) when (n = 5) = \"five\"\nsay size of gold\nsay count of [4, 5, 5] where it = 5";
    assert_eq!(says(source), "6\ntrue\nfive\nnot six\nfalse\n5\n10\nfive\n2\n");
    let rule = |is: &str| error(&format!("gold is 4\nwhen gold {is} 5, say \"Rich.\""));
    assert!(rule("=").contains("say becomes"));
    assert_eq!(rule("="), rule("is"));
    // Nothing can be put in a literal, so the = before one is in the test
    let size = |version: &str, n: &str| says(&format!("gold is 1\ndef size of (n) = \"some\"\ndef size of (n) when {version}\nsay size of {n}\nsay gold"));
    for (version, n) in [
        ("n = 5 = \"yes\"", "5"),
        ("n = -5 = \"yes\"", "(-5)"),
        ("n = \"a = b\" = \"yes\"", "\"a = b\""),
        ("n = true = \"yes\"", "true"),
        ("n = [1, 2] = \"yes\"", "[1, 2]"),
        ("n = 5 and gold = 1 = \"yes\"", "5"),
        ("n = 4 or n = 5 {\n  \"yes\"\n}", "5"),
        ("n = 5 {\n  \"yes\"\n}", "5"),
        ("n = 5 = {\"yes\"}", "5"),
    ] {
        assert_eq!(size(version, n), "yes\n1\n", "{version}");
        assert_eq!(size(version, "7"), "some\n1\n", "{version}");
    }
    assert_eq!(says("gold is 1\ndef earn (n) = nothing\ndef earn (n) when n = 5 = gold = 6\nearn 5\nsay gold"), "6\n");
    // A body that is only a literal is still the body
    assert_eq!(says("rich is true\ndef size of (n) = 1\ndef size of (n) when rich = 5\nsay size of 2"), "5\n");
    // Otherwise, which = ends the test has to be plain
    for test in ["when n = gold = 6", "when n is 5 = gold = 6"] {
        assert!(error(&format!("gold is 1\ndef size of (n) {test}")).contains("this could mean two things"));
    }
    assert_eq!(says("def size of (n) when n is 5 = \"a = b\" // a = b\nsay size of 5"), "a = b\n");
    // A variable's name is still not made of what only looks like one
    assert!(error("glod + 1 = 5").contains("glod"));
}

#[test]
fn a_property_can_go_before_its_owner() {
    let ships = "ship is a subclass of entity\nhull is a property of ships\nThe Heron is a ship\n";
    assert_eq!(says(&format!("{ships}the hull of the Heron is 50\nthe hull of the Heron -= 5\nsay the Heron's hull\nsay hull of the Heron + 1")), "45\n46\n");
    assert_eq!(says(&format!("{ships}the article of a ship is \"the\"\nsay \"[a Heron]\"")), "The Heron\n");
    // A routine goes first, and so does the library's own "count of"
    assert_eq!(says(&format!("{ships}def hull of (x) = \"routine\"\nsay hull of the Heron")), "routine\n");
    assert_eq!(says("count is a property\nsay count of [1, 2]"), "2\n");
    // One that isn't a property is a variable still
    assert_eq!(says("the king of spades is 10\nsay king of spades"), "10\n");
}

/// Code in a property is told and denied as it is in a variable, by the
/// compiler and in play.
#[test]
fn code_in_a_property_can_be_told() {
    let source = "plan is a property\nlit is an adjective\nx is 0\nThe lamp is an item in the den\nthe lamp's plan is {it is lit}\n";
    let told = "the lamp's plan\nsay the lamp is lit\nnot the lamp's plan\nsay the lamp is lit";
    assert_eq!(says(&format!("The den is a room\n{source}{told}")), "true\nfalse\n");
    let typed = format!("{source}when typing \"go\" {{\n{told}\n}}\nwhen typing \"ask\", if the lamp's plan, say \"lit\" else say \"dark\"\nwhen typing \"deny\" {{\nthe lamp's plan is 5\nnot the lamp's plan\n}}");
    let said = play(&typed, 1, &["go", "ask", "deny"]);
    assert_eq!(said[..2], ["true\nfalse", "dark"]);
    // There is nothing in a number to make false
    assert!(said[2].contains("this can't be made false"), "{}", said[2]);
}

#[test]
fn a_block_left_open_ends_with_its_statement() {
    // What is in it was never declared, though a later line has a brace
    // that would close it
    let wrong = error("compile { compile {\nthe attic is a room\n}\nwhen preparing {\n}");
    assert!(wrong.contains("from \"attic is a room\""), "{wrong}");
}

#[test]
fn the_sample_games_can_be_won() {
    for (story, script) in [
        (include_str!("../games/bedroom.cas"), "prepare"),
        (include_str!("../games/house.cas"), include_str!("../games/house.txt")),
    ] {
        let last = with_stack(move || {
            let mut vm = Vm::default();
            vm.compile_text(story, "story.cas").unwrap_or_else(|e| panic!("{}", e.join("\n")));
            let (mut game, _) = Game::start(from_file(vm.world), 1, "unused.sav".into());
            script.lines().map(|line| game.turn(line)).last().unwrap()
        });
        assert!(last.contains("You have won"), "{last}");
    }
}
