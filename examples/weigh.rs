//! What takes up the room in a story file. Run:
//! cargo run --release --example weigh -- games/house.cax

use calmadventure::play::read_world;
use calmadventure::with_stack;
use calmadventure::world::Body;

fn size<T: serde::Serialize>(value: &T) -> usize {
    postcard::to_stdvec(value).map_or(0, |bytes| bytes.len())
}

fn main() {
    let path = std::env::args().nth(1).expect("the path of a .cax");
    with_stack(move || {
        let bytes = std::fs::read(&path).expect("a file");
        let world = read_world(&bytes).unwrap_or_else(|_| panic!("that isn't a story"));
        println!("{path}: {} bytes", bytes.len());
        let part = |name: &str, size: usize| println!("  {name:28}{size:8}  {:3}%", size * 100 / bytes.len());
        let defs = || world.defs.iter();
        let source: usize = defs().map(|d| if let Body::Source { text, .. } = &d.body { size(text) } else { 0 }).sum();
        let code: usize = defs().map(|d| size(&d.compiled)).sum();
        let heads: usize = defs().map(|d| size(&d.head) + size(&d.file) + size(&d.line)).sum();
        let patterns: usize = defs().map(|d| size(&d.elems)).sum();
        part("definitions, all", size(&world.defs));
        part("  source text of bodies", source);
        part("  matched code of bodies", code);
        part("  patterns", patterns);
        part("  headings, files and lines", heads);
        part("objects", size(&world.objects));
        part("variables", size(&world.variables));
        part("names", size(&world.names));
        part("groups", size(&world.groups));
        part("symbols", size(&world.metas));
        part("properties", size(&world.properties));
        part("watches and memories", size(&world.watches) + size(&world.memories));
        println!("  {} definitions, {} things", world.defs.len(), world.objects.len());
    });
}
