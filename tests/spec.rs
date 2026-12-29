//! That docs/cavm.md has the right numbers, names and flags for every
//! opcode, nothing that isn't there any more, and the right file format.

use calmadventure::code::*;
use calmadventure::file::{flat, unflat, write_world};
use calmadventure::host::HostCall;
use calmadventure::pack::pack;
use calmadventure::vm::{Mode, Vm};
use calmadventure::with_stack;
use calmadventure::world::World;

const SPEC: &str = include_str!("../docs/cavm.md");

/// The number, name and flags of each opcode a section has an entry for,
/// in the order they come.
fn entries(section: &str) -> Vec<(u8, String, Vec<String>)> {
    let from = SPEC.find(&format!("\n## {section}")).unwrap() + 1;
    let to = SPEC[from..].find("\n## ").map_or(SPEC.len(), |end| from + end);
    let mut found = Vec::new();
    // What comes before the first entry is about how they are written
    for entry in SPEC[from..to].split("\n### ").skip(1) {
        for line in entry.lines() {
            let Some((number, rest)) = line.split_once("  ") else { continue };
            let Ok(number) = number.parse() else { continue };
            let name = rest.split_whitespace().next().unwrap().to_string();
            let flags = rest.split('[').skip(1).filter_map(|f| f.split_once(']')).map(|(f, _)| f.to_string()).collect();
            found.push((number, name, flags));
        }
    }
    found
}

#[test]
fn every_host_call_is_in_the_spec() {
    let real: Vec<_> = HostCall::ALL
        .iter()
        .map(|call| {
            let flags = [
                ("lazy", call.is_form()),
                ("writes", call.writes()),
                ("eval only", !call.can(Mode::Assert)),
                ("retract", call.can(Mode::Retract)),
            ];
            let flags: Vec<String> = flags.iter().filter(|(_, is)| *is).map(|(flag, _)| flag.to_string()).collect();
            (HOST + *call as u8, call.name().to_string(), flags)
        })
        .collect();
    assert_eq!(entries("12. "), real);
}

#[test]
fn every_core_opcode_is_in_the_spec() {
    let real = [
        (NOTHING, "nothing"), (FALSE, "false"), (TRUE, "true"), (NUMBER, "number"), (VALUE, "value"), (OBJECT, "object"),
        (VARIABLE, "variable"), (HOLE, "hole"), (HELD, "held"), (PASSED, "passed"), (PLACE, "place"), (PACKET, "closure"),
        (BLOCK, "block"), (LETS, "block"), (LET, "let"), (LIST, "list"), (KNOWING, "using"), (DEFERRED, "deferred"),
        (CALL, "call"), (CHOICE, "undecided"), (AGAIN, "again"), (ONCE, "once"), (LATER, "later"),
    ];
    let listed: Vec<_> = entries("11. ").into_iter().map(|(number, name, _)| (number, name)).collect();
    let real: Vec<_> = real.iter().map(|(number, name)| (*number, name.to_string())).collect();
    assert_eq!(listed, real);
}

/// The examples themselves are checked by tests/guide.rs.
#[test]
fn every_opcode_has_an_example() {
    let spec = SPEC.replace("\r\n", "\n");
    let mut without = Vec::new();
    for section in ["\n## 11. ", "\n## 12. "] {
        let from = spec.find(section).unwrap() + 1;
        let to = spec[from..].find("\n## ").map_or(spec.len(), |end| from + end);
        let section = &spec[from..to];
        // Every other part is inside a fence, and begins with its kind. Some
        // entries share an example, so any in the section will do
        let fenced: Vec<_> = section.split("```").skip(1).step_by(2).collect();
        let of = |kind: &str| fenced.iter().filter(|f| f.starts_with(kind)).copied().collect::<String>();
        let (source, code) = (of("cas"), of("code"));
        for line in section.lines() {
            let Some((number, rest)) = line.split_once("  ") else { continue };
            let Ok(number) = number.parse::<u8>() else { continue };
            let name = rest.split_whitespace().next().unwrap();
            let shown = if number >= HOST { source.contains(&format!("@{name}(")) } else { code.split_whitespace().any(|w| w.trim_end_matches(',') == name) };
            if !shown {
                without.push(name.to_string());
            }
        }
    }
    // Nothing that compiles has this one in it
    assert_eq!(without, ["undecided"]);
}

#[test]
fn the_format_is_the_one_described() {
    let file = write_world(&World::default()).unwrap();
    let end = file.iter().position(|b| *b == b'\n').unwrap();
    let format = std::str::from_utf8(&file[..end]).unwrap();
    assert!(SPEC.contains(&format!("The bytes `{format}`")), "the spec isn't about {format}");
}

/// What is in a file: names, host calls, chunks and the world.
type Parts = (Vec<String>, Vec<(u8, String)>, Vec<Vec<u8>>, Vec<u8>);

fn house() -> Vec<u8> {
    let mut vm = Vm::default();
    vm.compile_text(include_str!("../games/house.cas"), "house.cas").unwrap_or_else(|e| panic!("{}", e.join("\n")));
    flat(&pack(vm.world, false)).unwrap()
}

/// A file from a version that has the host calls in another order is the
/// same story.
#[test]
fn host_calls_are_known_by_name() {
    with_stack(|| {
        let ours = house();
        let (names, mut calls, mut chunks, world): Parts = postcard::from_bytes(&ours).unwrap();
        assert!(calls.len() > 50);
        let theirs = |op: u8| u8::MAX - (op - HOST);
        for (op, _) in &mut calls {
            *op = theirs(*op);
        }
        for chunk in &mut chunks {
            // The code comes first, and nothing else has to be understood
            let (bytes, rest) = postcard::take_from_bytes::<Vec<u8>>(chunk).unwrap();
            let mut code = Chunk { bytes, ..Chunk::default() };
            for (at, call) in code.host_calls(&call_of).unwrap() {
                assert_eq!(code.bytes[at], HOST + call as u8);
                code.bytes[at] = theirs(code.bytes[at]);
            }
            *chunk = [postcard::to_stdvec(&code.bytes).unwrap(), rest.to_vec()].concat();
        }
        let moved = postcard::to_stdvec(&(names, calls, chunks, world)).unwrap();
        assert!(moved != ours);
        assert!(flat(&unflat(&moved).unwrap()).unwrap() == ours, "it isn't the same story");
    });
}

#[test]
fn a_host_call_that_is_not_here_is_named() {
    with_stack(|| {
        let (names, mut calls, chunks, world): Parts = postcard::from_bytes(&house()).unwrap();
        calls[0].1 = "wobble".into();
        let wrong = unflat(&postcard::to_stdvec(&(names, calls, chunks, world)).unwrap()).err().unwrap();
        assert_eq!(wrong, "it uses @wobble, which this version of CalmAdventure doesn't have");
    });
}
