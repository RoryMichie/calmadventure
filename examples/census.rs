//! What story files are made of, and how fast the machine runs: the figures
//! in `docs/cavm.md`.
//! `cargo run --release --example census -- games/house.cas`, with as many
//! stories as you like.

use calmadventure::code::*;
use calmadventure::file::{flat, read_world, write_world};
use calmadventure::host::HostCall;
use calmadventure::pack::pack;
use calmadventure::vm::Vm;
use calmadventure::world::*;
use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;
use std::time::Instant;

#[derive(Default)]
struct Census {
    seen: HashSet<*const Chunk>,
    counts: BTreeMap<u8, usize>,
    bytes: usize,
    names: usize,
    values: usize,
    deepest: usize,
}

impl Census {
    fn chunk(&mut self, chunk: &ChunkRef) {
        if !self.seen.insert(Rc::as_ptr(&chunk.0)) {
            return;
        }
        self.bytes += chunk.bytes.len();
        self.names += chunk.names.len();
        self.values += chunk.values.len();
        self.instruction(chunk, &mut 0, 1);
        chunk.values.iter().for_each(|v| self.value(v));
    }

    fn value(&mut self, value: &Value) {
        match value {
            Value::Code(code) => {
                self.chunk(&code.chunk);
                let mut env = &code.env;
                while let Some(frame) = env {
                    frame.values.iter().for_each(|v| self.value(v));
                    env = &frame.parent;
                }
            }
            Value::Quote { parts: items, .. } | Value::List(items) => items.iter().for_each(|v| self.value(v)),
            _ => {}
        }
    }

    fn instruction(&mut self, chunk: &Chunk, at: &mut usize, depth: usize) {
        self.deepest = self.deepest.max(depth);
        let op = chunk.byte(at);
        *self.counts.entry(op).or_default() += 1;
        let inside = match op {
            NOTHING | FALSE | TRUE | CHOICE => 0,
            NUMBER | VALUE | OBJECT | VARIABLE | HOLE | PLACE => {
                chunk.number(at);
                0
            }
            HELD | PASSED | AGAIN | ONCE | LATER => 1,
            PACKET | LET => {
                chunk.number(at);
                1
            }
            BLOCK | LETS | LIST => chunk.count(at),
            KNOWING | DEFERRED => {
                chunk.names(at);
                1
            }
            CALL => {
                chunk.number(at);
                chunk.count(at)
            }
            _ => chunk.count(at),
        };
        let measured = op >= HOST && HostCall::ALL[(op - HOST) as usize].is_form();
        for _ in 0..inside {
            if measured {
                chunk.number(at);
            }
            self.instruction(chunk, at, depth + 1);
        }
    }
}

fn name(op: u8) -> String {
    const CORE: [&str; 23] = [
        "nothing", "false", "true", "number", "value", "object", "variable", "hole", "held", "passed", "place", "closure", "block", "lets", "let",
        "list", "using", "deferred", "call", "undecided", "again", "once", "later",
    ];
    if op >= HOST { format!("@{}", HostCall::ALL[(op - HOST) as usize].name()) } else { CORE[op as usize].into() }
}

fn story(path: &str) {
    let source = std::fs::read_to_string(path).unwrap();
    let mut vm = Vm::default();
    vm.compile_text(&source, path).unwrap_or_else(|e| panic!("{}", e.join("\n")));
    let all = vm.world.defs.len();
    let world = pack(vm.world, true);
    let whole = flat(&world).unwrap().len();
    let file = write_world(&world).unwrap();

    let mut census = Census::default();
    for def in world.defs.iter() {
        if let Some(chunk) = &*def.code.borrow() {
            census.chunk(chunk);
        }
        if let Body::Packet(value) = &def.body {
            census.value(value);
        }
    }
    world.objects.iter().flat_map(|o| o.props.values()).for_each(|v| census.value(v));
    world.variables.iter().for_each(|v| census.value(v));
    world.watches.iter().for_each(|w| [&w.test, &w.body].into_iter().for_each(|v| census.value(v)));
    world.memories.iter().for_each(|m| census.value(&m.test));

    let total: usize = census.counts.values().sum();
    let kept = world.defs.iter().filter(|d| !d.is_gone()).count();
    println!("\n{path}: {} lines", source.lines().count());
    println!("  file {} bytes, {whole} before compression; {kept} of {all} definitions kept", file.len());
    println!("  {} objects, {} variables, {} chunks", world.objects.len(), world.variables.len(), census.seen.len());
    println!("  {} bytes of code, {total} instructions, {:.2} bytes each, {} deep at most", census.bytes, census.bytes as f64 / total as f64, census.deepest);
    println!("  {} names and {} values in chunk tables", census.names, census.values);
    let core: usize = census.counts.iter().filter(|(op, _)| **op < HOST).map(|(_, n)| n).sum();
    println!("  {:.1}% core instructions; {} different opcodes used", core as f64 * 100.0 / total as f64, census.counts.len());
    let mut counts: Vec<_> = census.counts.into_iter().collect();
    counts.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    let most = counts.iter().take(14).map(|(op, n)| format!("{} {:.1}%", name(*op), *n as f64 * 100.0 / total as f64));
    println!("  {}", most.collect::<Vec<_>>().join(", "));

    let mut reads: Vec<f64> = (0..21).map(|_| {
        let began = Instant::now();
        std::hint::black_box(read_world(&file).unwrap());
        began.elapsed().as_secs_f64() * 1000.0
    }).collect();
    reads.sort_by(f64::total_cmp);
    println!("  read in {:.2} ms", reads[10]);
}

/// How long small pieces of code take, run many times over.
fn speed() {
    let source = "use kernel.cai\nn is a number\nL is a list\ndef same (x) = x\ndef fib (x) {\n  if x < 2 {\n    x\n  } else {\n    (fib (x - 1)) + (fib (x - 2))\n  }\n}\n\
        match in root: #t-empty = @while(n < 1000000, n += 1)\n\
        match in root: #t-call = @while(n < 1000000, n is same (n + 1))\n\
        match in root: #t-append = @while(n < 1000000, { add n to L\n n += 1 })\n\
        match in root: #t-fib = n is fib 24\n";
    let mut vm = Vm::default();
    vm.compile_text(source, "speed.cas").unwrap_or_else(|e| panic!("{}", e.join("\n")));
    let file = write_world(&pack(vm.world, true)).unwrap();
    println!("\nSpeed, best of 5");
    for (test, times, what) in [
        ("t-empty", 1_000_000.0, "a loop adding one to a variable"),
        ("t-call", 1_000_000.0, "the same through a call"),
        ("t-append", 1_000_000.0, "the same, appending to a list"),
        ("t-fib", 150_049.0, "a call of fib (24)"),
    ] {
        let best = (0..5).map(|_| {
            let mut vm = Vm::new(read_world(&file).unwrap());
            let stream = vec![vm.world.meta(test)];
            let began = Instant::now();
            vm.execute(stream).unwrap_or_else(|e| panic!("{test}: {e:?}"));
            began.elapsed().as_secs_f64()
        }).fold(f64::MAX, f64::min);
        println!("  {what}: {:.0} ns", best * 1e9 / times);
    }
}

fn main() {
    let paths: Vec<String> = std::env::args().skip(1).collect();
    calmadventure::with_stack(move || {
        paths.iter().for_each(|path| story(path));
        speed();
    });
}
