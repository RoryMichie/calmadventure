//! That docs/cavm.md has the right numbers: every host call under its own,
//! nothing that isn't there any more, and the format of a story file.

use calmadventure::code::HOST;
use calmadventure::file::write_world;
use calmadventure::host::HostCall;
use calmadventure::world::World;

const SPEC: &str = include_str!("../docs/cavm.md");

/// The number and name of each host call in the spec's tables, and whether
/// it is marked as changing the world.
fn listed() -> Vec<(usize, String, bool)> {
    SPEC.lines()
        .filter_map(|line| {
            let (number, rest) = line.strip_prefix("| ")?.split_once(" | `@")?;
            let (name, rest) = rest.split_once('(')?;
            let (_, after) = rest.split_once('`')?;
            Some((number.parse().ok()?, name.to_string(), after.starts_with(" *")))
        })
        .collect()
}

#[test]
fn every_host_call_is_in_the_spec() {
    let real: Vec<_> = HostCall::ALL.iter().map(|call| (HOST as usize + *call as usize, call.name().to_string(), call.writes())).collect();
    assert_eq!(listed(), real);
}

#[test]
fn forms_are_marked() {
    for call in HostCall::ALL {
        let row = SPEC.lines().find(|line| line.starts_with("| ") && line.contains(&format!(" | `@{}(", call.name()))).unwrap();
        assert_eq!(row.contains("| Form. "), call.is_form(), "{row}");
    }
}

#[test]
fn the_format_is_the_one_described() {
    let file = write_world(&World::default()).unwrap();
    let end = file.iter().position(|b| *b == b'\n').unwrap();
    let format = std::str::from_utf8(&file[..end]).unwrap();
    assert!(SPEC.contains(&format!("The bytes `{format}`")), "the spec isn't about {format}");
}
