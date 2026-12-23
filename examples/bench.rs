//! How time grows with the size of a story.
//! `cargo run --release --example bench -- 10 100 300`: rooms, each with
//! four things, a rule of its own, and every third a command.

use calmadventure::file::{read_world, write_world};
use calmadventure::pack::pack;
use calmadventure::vm::Vm;
use std::fmt::Write;
use std::time::{Duration, Instant};

fn story(rooms: usize) -> String {
    let mut s = String::from("use stdlib.cai\nvisits is a number\n");
    for i in 0..rooms {
        writeln!(s, "The chamber{i} is a room").unwrap();
        if i == 0 {
            s.push_str("play begins here\n");
        }
        writeln!(s, "description \"This is chamber {i}. You have been here [visits] times, and [if lamp{i} is open, \"it is open\" else \"it is shut\"].\"").unwrap();
        if i > 0 {
            writeln!(s, "The chamber{i} is north of the chamber{}", i - 1).unwrap();
        }
        writeln!(s, "The lamp{i} is an item in the chamber{i}\ndescription \"A lamp.\"").unwrap();
        writeln!(s, "The red box{i} is a container in the chamber{i}\nthe red box{i} is openable").unwrap();
        writeln!(s, "The coin{i} is an item in the red box{i}\nThe table{i} is a supporter in the chamber{i}").unwrap();
        writeln!(s, "when taking the lamp{i} {{\n  visits += 1\n  if visits > 3 and lamp{i} is not open, say \"Again?\"\n}}\nwhen the player has taken the lamp{i}, visits += 1").unwrap();
        if i % 3 == 0 {
            writeln!(s, "gesturing{i} is an action of person\nwhen gesturing{i}, say \"You gesture.\"\nwhen typing \"gesture{i} at [thing: visible]\", say \"You gesture at [the thing].\"").unwrap();
        }
    }
    s
}

fn ms(time: Duration) -> f64 {
    time.as_secs_f64() * 1000.0
}

fn measure(rooms: usize) {
    let source = story(rooms);
    let began = Instant::now();
    let mut vm = Vm::default();
    vm.compile_text(&source, "bench.cas").unwrap_or_else(|e| panic!("{}", e.join("\n")));
    let compile = began.elapsed();
    let (lines, patterns) = (source.lines().count(), vm.world.defs.len());
    let file = write_world(&pack(vm.world, true)).unwrap();
    let bytes = file.len();
    let began = Instant::now();
    let mut vm = Vm::new(read_world(&file).unwrap());
    let read = began.elapsed();
    let began = Instant::now();
    vm.start(1).unwrap();
    let start = began.elapsed();
    println!("\n{rooms} rooms, {lines} lines, {} things, {patterns} patterns", vm.world.objects.len());
    println!("  compile {:9.1} ms, read {:7.2} ms, start {:7.2} ms, story file {} KB", ms(compile), ms(read), ms(start), bytes / 1024);

    let began = Instant::now();
    let copies: Vec<_> = (0..20).map(|_| vm.world.clone()).collect();
    println!("  snapshot {:8.3} ms", ms(began.elapsed()) / copies.len() as f64);
    drop(copies);

    // Each with what puts it back, so that it is a real one every time
    let pairs = [("take lamp0", "drop lamp0"), ("north", "south"), ("wait", "look"), ("inventory", "x red box0"), ("blah", "take moon")];
    for pair in pairs {
        let mut times: [Vec<Duration>; 2] = Default::default();
        for _ in 0..15 {
            for (line, times) in [pair.0, pair.1].iter().zip(&mut times) {
                let began = Instant::now();
                vm.turn(line).unwrap();
                times.push(began.elapsed());
            }
        }
        for (line, mut times) in [pair.0, pair.1].iter().zip(times) {
            times.sort();
            println!("  {line:12} {:8.3} ms", ms(times[times.len() / 2]));
        }
    }

    // The same story, asking something of each thing in it
    let watching = "glowing is an adjective\nwhen something becomes glowing, say \"It glows.\"\nwhen typing \"rub [x: visible]\" {\n  x is glowing\n  x is not glowing\n}";
    let mut vm = Vm::default();
    vm.compile_text(&format!("{source}{watching}"), "bench.cas").unwrap_or_else(|e| panic!("{}", e.join("\n")));
    let began = Instant::now();
    vm.start(1).unwrap();
    vm.turn("rub lamp0").unwrap();
    let first = began.elapsed();
    let began = Instant::now();
    vm.turn("rub lamp0").unwrap();
    println!("  watching each thing: {:.1} ms to begin, then {:.3} ms a change", ms(first), ms(began.elapsed()));
}

fn main() {
    let sizes: Vec<usize> = std::env::args().skip(1).filter_map(|a| a.parse().ok()).collect();
    let sizes = if sizes.is_empty() { vec![1, 30, 100] } else { sizes };
    calmadventure::with_stack(move || sizes.into_iter().for_each(measure));
}
