//! Bytecode. Matched code is a tree of `Node`s, which is good for working
//! out what was meant and poor for running. Once that is settled, it is
//! written out flat: each instruction is a byte, then its numbers, then the
//! instructions for whatever it is given. Nothing refers to a place by
//! where it is, only by how far on it is, so any piece can be moved.
//!
//! Since what an instruction is given follows it, a condition can still be
//! looked into while a game is being played (see `logic`), by reading it
//! back as `Node`s.
//!
//! Numbers are written seven bits to a byte, the lowest first, with the
//! top bit set on all but the last.

use crate::host::{takes_code, HostCall};
use crate::world::*;
use serde::{Deserialize, Serialize};
use std::fmt::Write;
use std::ops::Deref;
use std::rc::Rc;

/// One definition's code, or one statement's. Names and texts are kept
/// beside it, and it has their numbers.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Chunk {
    pub bytes: Vec<u8>,
    pub names: Vec<Name>,
    pub values: Vec<Value>,
}

/// A chunk shared by everything with a packet in it. However many there
/// are, a file has it once: see `file`.
#[derive(Debug, Clone, Default)]
pub struct ChunkRef(pub Rc<Chunk>);

impl Deref for ChunkRef {
    type Target = Chunk;
    fn deref(&self) -> &Chunk {
        &self.0
    }
}

/// A closure, called a packet throughout the source: where its code is, and what the holes in it held when it was
/// made.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Code {
    pub chunk: ChunkRef,
    pub at: u32,
    pub env: Env,
    /// What it can use of what `@bind-name` has just named.
    pub knowing: Vec<Name>,
}

impl PartialEq for Code {
    /// The same code is the same, wherever it is.
    fn eq(&self, other: &Code) -> bool {
        self.knowing == other.knowing
            && self.env == other.env
            && ((Rc::ptr_eq(&self.chunk.0, &other.chunk.0) && self.at == other.at) || self.read(None) == other.read(None))
    }
}

impl Code {
    /// The whole of what some matched code comes to.
    pub fn of(node: &Node) -> Code {
        Code { chunk: assemble(node), at: 0, env: None, knowing: Vec::new() }
    }

    /// The code as a tree. Without a world, the holes of what it uses have
    /// no names.
    pub fn read(&self, world: Option<&World>) -> Rc<Node> {
        let node = read(&self.chunk, &mut (self.at as usize), world);
        if self.knowing.is_empty() { node } else { Rc::new(Node::Named(self.knowing.clone(), node)) }
    }
}

// The instructions. Those from `HOST` up are host calls, each with how many
// arguments it has

pub const NOTHING: u8 = 0;
pub const FALSE: u8 = 1;
pub const TRUE: u8 = 2;
/// A number, with the sign as its lowest bit.
pub const NUMBER: u8 = 3;
/// Any other value, by its number in the chunk.
pub const VALUE: u8 = 4;
pub const OBJECT: u8 = 5;
pub const VARIABLE: u8 = 6;
/// What is in a hole, run.
pub const HOLE: u8 = 7;
/// What is in a hole, not run. The `HOLE` that would run it follows.
pub const HELD: u8 = 8;
/// The same if there is such a hole, and otherwise a packet asking for it.
pub const PASSED: u8 = 9;
/// Where something made by `let` is kept.
pub const PLACE: u8 = 10;
/// How long what follows is, and a packet of it.
pub const PACKET: u8 = 11;
/// How many statements follow.
pub const BLOCK: u8 = 12;
/// The same, where some are `LET`.
pub const LETS: u8 = 13;
pub const LET: u8 = 14;
pub const LIST: u8 = 15;
/// How many names, and those, for the code that follows to know.
pub const KNOWING: u8 = 16;
/// The same, for the packet that the code that follows gives.
pub const DEFERRED: u8 = 17;
/// A definition's number, how many holes it has, and what goes in each.
pub const CALL: u8 = 18;
pub const CHOICE: u8 = 19;
/// What follows is asked, and its answer run if it is a packet.
pub const AGAIN: u8 = 20;
/// The answer of what follows isn't to be run, although it is given to
/// something that would.
pub const ONCE: u8 = 21;
/// `AGAIN` for one of several arguments, but not until all have been asked.
pub const LATER: u8 = 22;
pub const HOST: u8 = 32;

impl Chunk {
    pub fn byte(&self, at: &mut usize) -> u8 {
        let byte = self.bytes[*at];
        *at += 1;
        byte
    }

    #[inline]
    pub fn number(&self, at: &mut usize) -> u64 {
        let first = self.byte(at);
        if first < 0x80 {
            return first as u64;
        }
        let mut number = (first & 0x7f) as u64;
        let mut shift = 7;
        loop {
            let byte = self.byte(at);
            number |= ((byte & 0x7f) as u64) << shift;
            if byte < 0x80 {
                return number;
            }
            shift += 7;
        }
    }

    pub fn count(&self, at: &mut usize) -> usize {
        self.number(at) as usize
    }

    pub fn signed(&self, at: &mut usize) -> i64 {
        let number = self.number(at);
        (number >> 1) as i64 ^ -((number & 1) as i64)
    }

    pub fn name(&self, at: &mut usize) -> Name {
        let index = self.count(at);
        self.names[index]
    }

    pub fn names(&self, at: &mut usize) -> Vec<Name> {
        let count = self.count(at);
        (0..count).map(|_| self.name(at)).collect()
    }

    /// Where each host call is in the bytes, and which it is. `call_of`
    /// says what a number means, as a file can have numbers of its own. If
    /// it doesn't know one, this gives nothing.
    pub fn host_calls(&self, call_of: &dyn Fn(u8) -> Option<HostCall>) -> Option<Vec<(usize, HostCall)>> {
        let mut found = Vec::new();
        self.find_calls(&mut 0, call_of, &mut found)?;
        Some(found)
    }

    fn find_calls(&self, at: &mut usize, call_of: &dyn Fn(u8) -> Option<HostCall>, found: &mut Vec<(usize, HostCall)>) -> Option<()> {
        let place = *at;
        let mut measured = false;
        let inside = match self.byte(at) {
            NOTHING | FALSE | TRUE | CHOICE => 0,
            NUMBER | VALUE | OBJECT | VARIABLE | HOLE | PLACE => {
                self.number(at);
                0
            }
            HELD | PASSED => {
                *at += 1;
                self.number(at);
                0
            }
            PACKET | LET => {
                self.number(at);
                1
            }
            KNOWING | DEFERRED => {
                for _ in 0..self.count(at) {
                    self.number(at);
                }
                1
            }
            BLOCK | LETS | LIST => self.count(at),
            CALL => {
                self.number(at);
                self.count(at)
            }
            AGAIN | ONCE | LATER => 1,
            op => {
                let call = call_of(op)?;
                found.push((place, call));
                measured = call.is_form();
                self.count(at)
            }
        };
        for _ in 0..inside {
            if measured {
                self.number(at);
            }
            self.find_calls(at, call_of, found)?;
        }
        Some(())
    }
}

/// The host call that has a number in this build.
pub fn call_of(op: u8) -> Option<HostCall> {
    HostCall::ALL.get(op.checked_sub(HOST)? as usize).copied()
}

// Writing

#[derive(Default)]
struct Assembler {
    names: Vec<Name>,
    values: Vec<Value>,
}

pub fn assemble(node: &Node) -> ChunkRef {
    let mut assembler = Assembler::default();
    let mut bytes = Vec::new();
    assembler.node(node, &mut bytes);
    ChunkRef(Rc::new(Chunk { bytes, names: assembler.names, values: assembler.values }))
}

fn put(out: &mut Vec<u8>, mut number: u64) {
    while number >= 0x80 {
        out.push(number as u8 | 0x80);
        number >>= 7;
    }
    out.push(number as u8);
}

impl Assembler {
    fn name(&mut self, name: &Name, out: &mut Vec<u8>) {
        let index = self.names.iter().position(|n| n == name).unwrap_or_else(|| {
            self.names.push(*name);
            self.names.len() - 1
        });
        put(out, index as u64);
    }

    fn names(&mut self, names: &[Name], out: &mut Vec<u8>) {
        put(out, names.len() as u64);
        names.iter().for_each(|name| self.name(name, out));
    }

    /// Some code with how long it is before it, so that it can be passed
    /// over.
    fn measured(&mut self, node: &Node, out: &mut Vec<u8>) {
        let mut inside = Vec::new();
        self.node(node, &mut inside);
        put(out, inside.len() as u64);
        out.extend(inside);
    }

    fn all(&mut self, nodes: &[Rc<Node>], out: &mut Vec<u8>) {
        put(out, nodes.len() as u64);
        nodes.iter().for_each(|node| self.node(node, out));
    }

    fn node(&mut self, node: &Node, out: &mut Vec<u8>) {
        let mut plain = |op: u8, number: u64| {
            out.push(op);
            put(out, number);
        };
        match node {
            Node::Literal(Value::Nothing) => out.push(NOTHING),
            Node::Literal(Value::Bool(truth)) => out.push(if *truth { TRUE } else { FALSE }),
            Node::Literal(Value::Number(number)) => plain(NUMBER, ((*number << 1) ^ (*number >> 63)) as u64),
            Node::Object(id) | Node::Literal(Value::Object(id)) => plain(OBJECT, *id as u64),
            Node::Literal(value) => {
                let known = self.values.iter().position(|v| matches!((v, value), (Value::Text(a), Value::Text(b)) if a == b));
                let index = known.unwrap_or_else(|| {
                    self.values.push(value.clone());
                    self.values.len() - 1
                });
                plain(VALUE, index as u64);
            }
            Node::Variable(id) => plain(VARIABLE, *id as u64),
            Node::Local(name) => {
                out.push(HOLE);
                self.name(name, out);
            }
            Node::Packet(name) => {
                out.extend([HELD, HOLE]);
                self.name(name, out);
            }
            Node::Place(name) => {
                out.push(PLACE);
                self.name(name, out);
            }
            Node::Line(_, inner) => self.node(inner, out),
            // One that is only a hole says that what comes of it is run
            Node::Block(nodes) if nodes.len() == 1 && !bare(&nodes[0]).is_run_once() && !matches!(*nodes[0], Node::Let(..)) => self.node(&nodes[0], out),
            Node::Block(nodes) => {
                out.push(if nodes.iter().any(|n| matches!(**n, Node::Let(..))) { LETS } else { BLOCK });
                self.all(nodes, out);
            }
            Node::Let(name, inner) => {
                out.push(LET);
                self.name(name, out);
                self.node(inner, out);
            }
            Node::List(nodes) => {
                out.push(LIST);
                self.all(nodes, out);
            }
            Node::Named(names, inner) => {
                out.push(KNOWING);
                self.names(names, out);
                self.node(inner, out);
            }
            Node::Deferred(names, inner) => {
                out.push(DEFERRED);
                self.names(names, out);
                self.node(inner, out);
            }
            Node::Call { def, args } => {
                plain(CALL, *def as u64);
                put(out, args.len() as u64);
                for (_, arg) in args {
                    match arg {
                        Arg::Run(node) => self.node(node, out),
                        Arg::Unrun(node) => {
                            if let Node::Local(_) = **node {
                                out.push(PASSED);
                                self.node(node, out);
                            } else {
                                out.push(PACKET);
                                self.measured(node, out);
                            }
                        }
                    }
                }
            }
            Node::Host { name, args } => match (name, args.len()) {
                (HostCall::Nothing, 0) => out.push(NOTHING),
                (HostCall::True, 0) => out.push(TRUE),
                (HostCall::False, 0) => out.push(FALSE),
                _ => {
                    out.push(HOST + *name as u8);
                    put(out, args.len() as u64);
                    for (index, arg) in args.iter().enumerate() {
                        if name.is_form() {
                            self.measured(arg, out);
                        } else if let (Node::Local(hole), true) = (&**arg, takes_code(*name, index, args.len())) {
                            self.node(&Node::Packet(*hole), out);
                        } else {
                            self.node(arg, out);
                        }
                    }
                }
            },
            Node::Choice { .. } => out.push(CHOICE),
            Node::Packed(inner) => {
                out.push(PACKET);
                self.measured(inner, out);
            }
            Node::Passed(name) => {
                out.extend([PASSED, HOLE]);
                self.name(name, out);
            }
            Node::Again(inner) => {
                out.push(AGAIN);
                self.node(inner, out);
            }
            Node::Once(inner) => {
                out.push(ONCE);
                self.node(inner, out);
            }
            Node::Later(inner) => {
                out.push(LATER);
                self.node(inner, out);
            }
        }
    }
}

fn bare(node: &Rc<Node>) -> &Rc<Node> {
    if let Node::Line(_, inner) = &**node { bare(inner) } else { node }
}

// Reading it back

/// The code at a place as a tree, leaving `at` after it.
pub fn read(chunk: &Chunk, at: &mut usize, world: Option<&World>) -> Rc<Node> {
    let all = |at: &mut usize| {
        let count = chunk.count(at);
        (0..count).map(|_| read(chunk, at, world)).collect::<Vec<_>>()
    };
    Rc::new(match chunk.byte(at) {
        NOTHING => Node::Literal(Value::Nothing),
        FALSE => Node::Literal(Value::Bool(false)),
        TRUE => Node::Literal(Value::Bool(true)),
        NUMBER => Node::Literal(Value::Number(chunk.signed(at))),
        VALUE => Node::Literal(chunk.values[chunk.count(at)].clone()),
        OBJECT => Node::Object(chunk.number(at) as u32),
        VARIABLE => Node::Variable(chunk.number(at) as u32),
        HOLE => Node::Local(chunk.name(at)),
        HELD => {
            *at += 1;
            Node::Packet(chunk.name(at))
        }
        PASSED => {
            *at += 1;
            Node::Passed(chunk.name(at))
        }
        PACKET => {
            chunk.number(at);
            Node::Packed(read(chunk, at, world))
        }
        AGAIN => Node::Again(read(chunk, at, world)),
        ONCE => Node::Once(read(chunk, at, world)),
        LATER => Node::Later(read(chunk, at, world)),
        PLACE => Node::Place(chunk.name(at)),
        BLOCK | LETS => Node::Block(all(at)),
        LET => Node::Let(chunk.name(at), read(chunk, at, world)),
        LIST => Node::List(all(at)),
        KNOWING => Node::Named(chunk.names(at), read(chunk, at, world)),
        DEFERRED => Node::Deferred(chunk.names(at), read(chunk, at, world)),
        CALL => {
            let def = chunk.count(at);
            let count = chunk.count(at);
            let mut args = Vec::with_capacity(count);
            for index in 0..count {
                let name = world.and_then(|w| w.defs[def].params.get(index).copied()).unwrap_or_default();
                args.push((name, match chunk.bytes[*at] {
                    PACKET => {
                        *at += 1;
                        chunk.number(at);
                        Arg::Unrun(read(chunk, at, world))
                    }
                    PASSED => {
                        *at += 1;
                        Arg::Unrun(read(chunk, at, world))
                    }
                    _ => Arg::Run(read(chunk, at, world)),
                }));
            }
            Node::Call { def, args }
        }
        CHOICE => Node::Choice { start: 0, end: 0, options: Vec::new() },
        op => {
            let name = HostCall::ALL[(op - HOST) as usize];
            let count = chunk.count(at);
            let args = (0..count).map(|_| {
                if name.is_form() {
                    chunk.number(at);
                }
                read(chunk, at, world)
            });
            Node::Host { name, args: args.collect() }
        }
    })
}

// Writing it out for people

/// The code at a place, an instruction to a line with what it is given
/// indented under it. `packets` is what to call a packet kept as a value.
pub fn list(chunk: &Chunk, at: &mut usize, depth: usize, world: &World, packets: &dyn Fn(&Code) -> String, out: &mut String) {
    let place = *at;
    let (what, inside, measured) = instruction(chunk, at, world, packets);
    let _ = writeln!(out, "{place:5}{}{what}", " ".repeat(depth * 2 + 2));
    for _ in 0..inside {
        if measured {
            chunk.number(at);
        }
        list(chunk, at, depth + 1, world, packets, out);
    }
}

/// One instruction, leaving `at` where the first thing it is given begins.
/// Gives how many of those there are, and whether each has its length
/// before it.
pub fn instruction(chunk: &Chunk, at: &mut usize, world: &World, packets: &dyn Fn(&Code) -> String) -> (String, usize, bool) {
    let op = chunk.byte(at);
    let mut inside = 0;
    let mut measured = false;
    let names = |names: Vec<Name>| names.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(", ");
    let what = match op {
        NOTHING => "nothing".into(),
        FALSE => "false".into(),
        TRUE => "true".into(),
        NUMBER => format!("number {}", chunk.signed(at)),
        VALUE => format!("value {}", show_value(&chunk.values[chunk.count(at)], world, packets)),
        OBJECT => format!("object {}", show_value(&Value::Object(chunk.number(at) as u32), world, packets)),
        VARIABLE => format!("variable {}", variable(chunk.number(at) as u32, world)),
        HOLE => format!("hole {}", chunk.name(at)),
        HELD | PASSED => {
            *at += 1;
            format!("{} {}", if op == HELD { "held" } else { "passed" }, chunk.name(at))
        }
        PLACE => format!("place {}", chunk.name(at)),
        PACKET => {
            inside = 1;
            format!("closure, {} bytes", chunk.number(at))
        }
        BLOCK | LETS | LIST => {
            inside = chunk.count(at);
            format!("{} of {inside}", if op == LIST { "list" } else { "block" })
        }
        LET => {
            inside = 1;
            format!("let {}", chunk.name(at))
        }
        KNOWING | DEFERRED => {
            inside = 1;
            format!("{} {}", if op == KNOWING { "using" } else { "deferred, using" }, names(chunk.names(at)))
        }
        CALL => {
            let def = chunk.count(at);
            inside = chunk.count(at);
            let head = &world.defs[def].head;
            if head.is_empty() { format!("call {def}") } else { format!("call {def}: {head}") }
        }
        CHOICE => "undecided".into(),
        AGAIN | ONCE | LATER => {
            inside = 1;
            ["again", "once", "later"][(op - AGAIN) as usize].into()
        }
        _ => {
            let name = HostCall::ALL[(op - HOST) as usize];
            inside = chunk.count(at);
            measured = name.is_form();
            format!("@{}", name.name())
        }
    };
    (what, inside, measured)
}

fn variable(id: u32, world: &World) -> String {
    let name = world.names.iter().find(|(_, entity)| **entity == Entity::Variable(id)).map(|(name, _)| name.as_str());
    name.map_or_else(|| id.to_string(), |name| format!("{id}: {name}"))
}

/// A value on one line.
pub fn show_value(value: &Value, world: &World, packets: &dyn Fn(&Code) -> String) -> String {
    let all = |items: &Items| items.iter().map(|v| show_value(v, world, packets)).collect::<Vec<_>>().join(", ");
    match value {
        Value::Nothing => "nothing".into(),
        Value::Bool(truth) => truth.to_string(),
        Value::Number(number) => number.to_string(),
        Value::Text(text) => format!("{text:?}"),
        Value::Quote { parts, .. } => format!("template [{}]", all(parts)),
        Value::Code(code) => packets(code),
        Value::Object(id) => format!("{id}: {}", world.objects.get(*id as usize).map_or("", |o| &o.name)),
        Value::Property(id) => format!("property {}", world.properties.get(*id as usize).map_or("", |p| p)),
        Value::Variable(id) => format!("variable {}", variable(*id, world)),
        Value::List(items) => format!("[{}]", all(items)),
        Value::Stream(stream) => format!("stream {:?}", show(world, stream)),
        Value::Place(_) | Value::Cell(_) => format!("{value:?}"),
    }
}
