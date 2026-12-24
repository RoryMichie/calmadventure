//! What the images of the library have, and how long a story takes with and
//! without them: `cargo run --release --example image -- games/house.cas`.

use calmadventure::library::{image, kept, WHOLE};
use calmadventure::vm::Vm;
use std::path::Path;
use std::time::Instant;

fn main() {
    for file in WHOLE {
        let began = Instant::now();
        let bytes = match image(file) {
            Ok(bytes) => bytes,
            Err(why) => {
                println!("{file}: {why}");
                continue;
            }
        };
        let took = began.elapsed().as_secs_f64() * 1000.0;
        let (known, all) = kept(file).unwrap_or_default();
        println!("{file}: {} bytes, made in {took:.0} ms, with {known} of {all} definitions", bytes.len());
    }
    for path in std::env::args().skip(1) {
        for without_library in [true, false] {
            let mut times: Vec<f64> = (0..15)
                .map(|_| {
                    let mut vm = Vm::default();
                    vm.without_library = without_library;
                    let began = Instant::now();
                    if let Err(errors) = vm.compile_story(Path::new(&path)) {
                        println!("{}", errors.join("\n"));
                    }
                    began.elapsed().as_secs_f64() * 1000.0
                })
                .collect();
            times.sort_by(f64::total_cmp);
            println!("{path}, {}: {:.1} ms", if without_library { "from source" } else { "from an image" }, times[7]);
        }
    }
}
