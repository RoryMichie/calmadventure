//! That docs/cavm.md has every opcode by its name, with the right flags,
//! nothing that isn't there any more, and the right file format.

use calmadventure::code::*;
use calmadventure::file::{flat, unflat, write_world};
use calmadventure::host::HostCall;
use calmadventure::pack::pack;
use calmadventure::vm::{Mode, Vm};
use calmadventure::with_stack;
use calmadventure::world::World;

const SPEC: &str = include_str!("../docs/cavm.md");

/// A section, by how its heading begins.
fn section(name: &str) -> String {
    let spec = SPEC.replace("\r\n", "\n");
    let from = spec.find(&format!("\n## {name}")).unwrap() + 1;
    let to = spec[from..].find("\n## ").map_or(spec.len(), |end| from + end);
    spec[from..to].into()
}

/// The name and flags of each opcode a section has an entry for, sorted.
/// They are in the first fence under its heading, which has no kind.
fn entries(name: &str) -> Vec<(String, Vec<String>)> {
    let mut found = Vec::new();
    // What comes before the first entry is about how they are written
    for entry in section(name).split("\n### ").skip(1) {
        let Some((_, fence)) = entry.split_once("\n```") else { continue };
        let Some(lines) = fence.strip_prefix('\n') else { continue };
        for line in lines.lines().take_while(|line| *line != "```") {
            let name = line.split_whitespace().next().unwrap().to_string();
            let flags = line.split('[').skip(1).filter_map(|f| f.split_once(']')).map(|(f, _)| f.to_string()).collect();
            found.push((name, flags));
        }
    }
    found.sort();
    found
}

#[test]
fn every_host_call_is_in_the_spec() {
    let mut real: Vec<_> = HostCall::ALL
        .iter()
        .map(|call| {
            let flags = [
                ("lazy", call.is_form()),
                ("writes", call.writes()),
                ("eval only", !call.can(Mode::Assert)),
                ("retract", call.can(Mode::Retract)),
            ];
            let flags: Vec<String> = flags.iter().filter(|(_, is)| *is).map(|(flag, _)| flag.to_string()).collect();
            (call.name().to_string(), flags)
        })
        .collect();
    real.sort();
    assert_eq!(entries("12. "), real);
}

#[test]
fn every_core_opcode_is_in_the_spec() {
    // There are two kinds of block
    let mut real = [
        "nothing", "false", "true", "number", "value", "object", "variable", "hole", "held", "passed", "place", "closure",
        "block", "block", "let", "list", "using", "deferred", "call", "undecided", "again", "once", "later",
    ];
    assert_eq!(real.len(), LATER as usize + 1, "a core opcode isn't in this test");
    real.sort();
    let listed: Vec<_> = entries("11. ").into_iter().map(|(name, _)| name).collect();
    assert_eq!(listed, real);
}

/// The examples themselves are checked by tests/guide.rs.
#[test]
fn every_opcode_has_an_example() {
    let mut without = Vec::new();
    for (name, is_host) in [("11. ", false), ("12. ", true)] {
        let text = section(name);
        // Every other part is inside a fence, and begins with its kind. Some
        // entries share an example, so any in the section will do
        let fenced: Vec<_> = text.split("```").skip(1).step_by(2).collect();
        let of = |kind: &str| fenced.iter().filter(|f| f.starts_with(kind)).copied().collect::<String>();
        let (source, code) = (of("cas"), of("code"));
        for (name, _) in entries(name) {
            let shown = if is_host { source.contains(&format!("@{name}(")) } else { code.split_whitespace().any(|w| w.trim_end_matches(',') == name) };
            if !shown {
                without.push(name);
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
