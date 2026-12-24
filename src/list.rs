//! A story file as text, for people: `ca list story.cax`.

use crate::code::{self, show_value};
use crate::file::{flat, size};
use crate::pattern::char_of;
use crate::world::*;
use std::cell::RefCell;
use std::fmt::Write;
use std::rc::Rc;

/// The packets met so far. Each is listed once, and called by its number
/// wherever else it is.
#[derive(Default)]
struct Packets(RefCell<Vec<Code>>);

impl Packets {
    fn number(&self, code: &Code) -> String {
        let mut known = self.0.borrow_mut();
        let same = |c: &Code| Rc::ptr_eq(&c.chunk.0, &code.chunk.0) && c.at == code.at && c.env == code.env;
        let index = known.iter().position(same).unwrap_or_else(|| {
            known.push(code.clone());
            known.len() - 1
        });
        format!("packet {}", index + 1)
    }
}

/// A pattern as it would be written.
fn pattern(world: &World, elems: &[Elem]) -> String {
    let text = |syms: &[Sym]| syms.iter().filter_map(|c| char_of(*c)).collect::<String>();
    elems.iter().map(|elem| match elem {
        Elem::Literal(word) => text(word),
        Elem::Either(words) => words.iter().map(|w| text(w)).collect::<Vec<_>>().join("/"),
        Elem::Meta(sym) => show(world, &[*sym]),
        Elem::Space => " ".into(),
        Elem::Hole { name, kind: Kind::Group { group, each, .. } } => format!("({name}: {}{group})", if *each { "each " } else { "" }),
        Elem::Hole { name, kind } => format!("({name}: {})", format!("{kind:?}").to_lowercase()),
    }).collect()
}

/// What takes up the room, before it is compressed.
fn sizes(world: &World, out: &mut String) {
    let defs = || world.defs.iter();
    let whole = flat(world).map_or(0, |bytes| bytes.len());
    let patterns: usize = defs().map(|d| size(&d.elems)).sum();
    let heads: usize = defs().map(|d| size(&d.head) + size(&d.line)).sum();
    let things = size(&world.objects);
    let known = patterns + heads + things;
    let _ = writeln!(out, "{whole} bytes before it is compressed: {things} of things, {patterns} of patterns, {heads} of where in the source things were, and {} of code and the rest.", whole.saturating_sub(known));
}

/// Everything in a story. `length` is how long its file is.
pub fn story(world: &World, length: usize) -> String {
    let packets = Packets::default();
    let number = |code: &Code| packets.number(code);
    let value = |v: &Value| show_value(v, world, &number);
    let thing = |id: u32| value(&Value::Object(id));
    let mut out = String::new();
    let used = world.defs.iter().filter(|d| !d.is_gone()).count();
    let _ = writeln!(out, "{length} bytes, {} things, {} variables, {used} definitions.", world.objects.len(), world.variables.len());
    sizes(world, &mut out);

    out.push_str("\nThings\n");
    for (id, object) in world.objects.iter().enumerate() {
        let _ = write!(out, "{id}: {}", object.name);
        if let Some(parent) = object.parent {
            let _ = write!(out, ", a kind of {}", thing(parent));
        }
        if let Some(location) = object.location {
            let _ = write!(out, ", in {}", thing(location));
        }
        out.push('\n');
        for (key, held) in &object.props {
            let name = if *key >= OBJECT_KEYS { thing(key - OBJECT_KEYS) } else { world.properties[*key as usize].clone() };
            let _ = writeln!(out, "  {name}: {}", value(held));
        }
    }

    out.push_str("\nVariables\n");
    for (id, held) in world.variables.iter().enumerate() {
        let _ = writeln!(out, "{}: {}", value(&Value::Variable(id as u32)).trim_start_matches("variable "), value(held));
    }

    for (index, watch) in world.watches.iter().enumerate() {
        let each = if watch.each { ", of each thing" } else { "" };
        let _ = writeln!(out, "\nWatch {index}{each}: when {}, {}", value(&watch.test), value(&watch.body));
    }
    for (index, memory) in world.memories.iter().enumerate() {
        let of = memory.only.map_or("each thing".into(), thing);
        let _ = writeln!(out, "\nMemory {index}, of {of}: {}", value(&memory.test));
    }

    out.push_str("\nPatterns\n");
    for (group, defs) in world.groups.iter() {
        let _ = writeln!(out, "{group}");
        for index in defs {
            let _ = writeln!(out, "  {index}: {}", pattern(world, &world.defs[*index].elems));
        }
    }

    out.push_str("\nDefinitions\n");
    for (index, def) in world.defs.iter().enumerate().filter(|(_, d)| !d.is_gone()) {
        let head = if def.head.is_empty() { String::new() } else { format!(": {} ({}:{})", def.head, def.file, def.line) };
        let _ = writeln!(out, "{index}{head}");
        let when = |when: usize| format!(" when {when}{}", if def.instead { " instead" } else { "" });
        if let Some(test) = def.when {
            let _ = writeln!(out, " {}", when(test));
        }
        match &def.body {
            Body::Packet(held) => {
                let _ = writeln!(out, "  {}", value(held));
            }
            Body::Versions(versions) => {
                let _ = writeln!(out, "  whichever fits of {}", versions.iter().map(|v| v.to_string()).collect::<Vec<_>>().join(", "));
            }
            Body::Source { .. } => {
                if let Some(chunk) = &*def.code.borrow() {
                    code::list(chunk, &mut 0, 0, world, &number, &mut out);
                }
            }
        }
    }

    out.push_str("\nPackets\n");
    let mut index = 0;
    // Listing one can come across more
    loop {
        let next = packets.0.borrow().get(index).cloned();
        let Some(packet) = next else { break };
        index += 1;
        let _ = write!(out, "{index}");
        let mut env = &packet.env;
        while let Some(frame) = env {
            for (name, held) in frame.names.iter().zip(&frame.values) {
                let _ = write!(out, ", where {name} is {}", value(held));
            }
            env = &frame.parent;
        }
        if !packet.knowing.is_empty() {
            let _ = write!(out, ", knowing {}", packet.knowing.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(", "));
        }
        out.push('\n');
        code::list(&packet.chunk, &mut (packet.at as usize), 0, world, &number, &mut out);
    }
    out
}
