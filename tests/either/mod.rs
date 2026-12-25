//! Compiling a story with the image of the library, and again from its
//! source, which has to come to the same. A definition that is wrong in the
//! first may give no message and only do something else in play, so it is
//! what every one comes to that is compared.

use calmadventure::file::flat;
use calmadventure::pack::pack;
use calmadventure::vm::Vm;
use calmadventure::world::Node;
use std::path::PathBuf;
use std::rc::Rc;

pub struct Compiled {
    pub errors: Vec<String>,
    /// What each definition comes to, or its mistake.
    pub nodes: Vec<Result<Rc<Node>, String>>,
    /// Everything else, by what it is.
    rest: Vec<(&'static str, String)>,
    packed: Vec<u8>,
}

pub fn compile(source: &str, without_library: bool) -> Compiled {
    compile_in(PathBuf::new(), source, without_library)
}

/// The same, for a story in a folder that may have its own library.
pub fn compile_in(folder: PathBuf, source: &str, without_library: bool) -> Compiled {
    let mut vm = Vm::default();
    vm.dir = folder;
    vm.without_library = without_library;
    let errors = vm.compile_text(source, "test.cas").err().unwrap_or_default();
    let nodes = (0..vm.world.defs.len()).map(|index| vm.compiled(index)).collect();
    let world = &vm.world;
    let mut names: Vec<String> = world.names.iter().map(|n| format!("{n:?}")).collect();
    let mut plurals: Vec<String> = world.plurals.iter().map(|n| format!("{n:?}")).collect();
    names.sort();
    plurals.sort();
    let mut heads = String::new();
    for def in world.defs.iter() {
        heads += &format!("{} {}:{} {:?} {:?} {:?}\n", def.head, def.file, def.line, def.group, def.guard, def.when);
    }
    let rest = vec![
        ("what it says", vm.out.clone()),
        ("names", names.join("\n")),
        ("plurals", plurals.join("\n")),
        ("aliases", format!("{:?}", world.aliases)),
        ("verbs", format!("{:?}", world.verbs)),
        ("definitions", heads),
        ("groups", format!("{:?}", world.groups)),
        ("scopes", format!("{:?}", world.scopes)),
        ("things", format!("{:?}", world.objects)),
        ("variables", format!("{:?}", world.variables)),
        ("memories", format!("{:?}", world.memories)),
        ("relations", format!("{:?}", world.relations)),
        ("which story it is", world.story.to_string()),
    ];
    let packed = if errors.is_empty() { flat(&pack(vm.world, false)).unwrap() } else { Vec::new() };
    Compiled { errors, nodes, rest, packed }
}

impl Compiled {
    #[allow(dead_code)]
    pub fn said(&self) -> &str {
        &self.rest[0].1
    }
}

/// What is different, if anything is.
pub fn difference(from_image: &Compiled, from_source: &Compiled) -> Option<String> {
    let (one, other) = (from_image, from_source);
    if one.errors != other.errors {
        return Some(format!("mistakes: {:#?}\nfrom source: {:#?}", one.errors, other.errors));
    }
    for ((what, one), (_, other)) in one.rest.iter().zip(&other.rest) {
        if one != other {
            let line = one.lines().zip(other.lines()).find(|(a, b)| a != b).unwrap_or((one, other));
            let short = |text: &str| text.chars().take(1500).collect::<String>();
            return Some(format!("{what}: {}\nfrom source: {}", short(line.0), short(line.1)));
        }
    }
    for (index, (a, b)) in one.nodes.iter().zip(&other.nodes).enumerate() {
        if a != b {
            return Some(format!("definition {index}: {a:?}\nfrom source: {b:?}"));
        }
    }
    (one.packed != other.packed).then(|| "the story file, though all in it is the same".into())
}
