//! The places most likely to grow badly, one at a time.
//! `cargo run --release --example strain`

use calmadventure::play::write_world;
use calmadventure::vm::Vm;
use std::time::Instant;

const TOP: &str = "use stdlib.cai\nThe den is a room\nplay begins here\nn is a number\n";

fn compile(source: &str) -> (Vm, f64) {
    let began = Instant::now();
    let mut vm = Vm::default();
    vm.compile_text(&format!("{TOP}{source}"), "strain.cas").unwrap_or_else(|e| panic!("{}", e.join("\n")));
    (vm, began.elapsed().as_secs_f64() * 1000.0)
}

fn turn(vm: &mut Vm, line: &str) -> f64 {
    let began = Instant::now();
    vm.turn(line).unwrap_or_else(|e| panic!("{e:?}"));
    began.elapsed().as_secs_f64() * 1000.0
}

fn main() {
    calmadventure::with_stack(|| {
        let (_, base) = compile("");
        println!("library alone: {base:.0} ms");

        println!("\nloops: n += 1, a hundred thousand times");
        let (_, time) = compile("while n < 100000, n += 1");
        println!("  {:.0} ms", time - base);

        println!("\nbrackets inside each other");
        for depth in [2, 4, 6, 8, 10] {
            let (_, time) = compile(&format!("n is {}1{}", "(".repeat(depth), " + 1)".repeat(depth)));
            println!("  {depth:3}: {:.1} ms", time - base);
        }
        println!("\nthe same in a condition");
        for depth in [2, 4, 6, 8] {
            let (_, time) = compile(&format!("if {}n is 1{}, say \"x\"", "(".repeat(depth), ")".repeat(depth)));
            println!("  {depth:3}: {:.1} ms", time - base);
        }
        println!("\na sum of many parts on one line");
        for parts in [10, 40, 160] {
            let (_, time) = compile(&format!("n is 1{}", " + 1".repeat(parts)));
            println!("  {parts:3}: {:.1} ms", time - base);
        }
        println!("\nblocks inside each other");
        for depth in [2, 4, 8, 16] {
            let (_, time) = compile(&format!("{}say n\n{}", "if n is 1 {\n".repeat(depth), "}\n".repeat(depth)));
            println!("  {depth:3}: {:.1} ms", time - base);
        }
        println!("\none long block");
        for lines in [50, 200, 800] {
            let (_, time) = compile(&format!("def long {{\n{}}}", "  if n is 3, say \"three\"\n".repeat(lines)));
            println!("  {lines:3}: {:.1} ms", time - base);
        }

        println!("\nthings in one room: compile, look, take one");
        for things in [50, 200, 800] {
            let source: String = (0..things).map(|i| format!("The odd pebble{i} is an item in the den\n")).collect();
            let (mut vm, time) = compile(&source);
            vm.start(1).unwrap();
            println!("  {things:3}: {:.0} ms, {:.2} ms, {:.2} ms", time - base, turn(&mut vm, "look"), turn(&mut vm, "take pebble7"));
        }

        println!("\nverbs: compile, and one command");
        for verbs in [100, 400, 1600] {
            let source: String = (0..verbs).map(|i| format!("when typing \"verb{i} [x: visible]\", say \"{i}\"\n")).collect();
            let (mut vm, time) = compile(&source);
            vm.start(1).unwrap();
            println!("  {verbs:4}: {:.0} ms, {:.2} ms", time - base, turn(&mut vm, "verb7 me"));
        }

        println!("\na long session: the save grows by, and a turn takes");
        let (mut vm, _) = compile("The brass key is an item in the den\nThe iron key is an item in the den");
        vm.start(1).unwrap();
        let size = |vm: &Vm| write_world(&vm.world).unwrap().len() / 1024;
        let first = size(&vm);
        for turns in [1000, 2000, 4000] {
            for i in 0..turns / 2 {
                vm.turn(&format!("nonsense{i}")).unwrap();
                vm.turn("examine key").unwrap();
            }
            vm.take_output();
            println!("  {turns} more lines: {} KB, {:.3} ms", size(&vm) - first, turn(&mut vm, "look"));
        }
    });
}
