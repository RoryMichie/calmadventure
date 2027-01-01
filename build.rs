//! Reads the standard library once, when the program is built, so that no
//! story has to wait for it. See `src/library.rs`. This has the whole
//! compiler in it, since that is what reads it.
#![allow(dead_code, unused_imports)]

#[path = "src/article.rs"]
mod article;
#[path = "src/code.rs"]
mod code;
#[path = "src/depends.rs"]
mod depends;
#[path = "src/leaving.rs"]
mod leaving;
#[path = "src/english.rs"]
mod english;
#[path = "src/file.rs"]
mod file;
#[path = "src/gives.rs"]
mod gives;
#[path = "src/heads.rs"]
mod heads;
#[path = "src/hints.rs"]
mod hints;
#[path = "src/host.rs"]
mod host;
#[path = "src/inline.rs"]
mod inline;
#[path = "src/library.rs"]
mod library;
#[path = "src/list.rs"]
mod list;
#[path = "src/logic.rs"]
mod logic;
#[path = "src/matcher.rs"]
mod matcher;
#[path = "src/modes.rs"]
mod modes;
#[path = "src/name.rs"]
mod name;
#[path = "src/pack.rs"]
mod pack;
#[path = "src/path.rs"]
mod path;
#[path = "src/pattern.rs"]
mod pattern;
#[path = "src/relation.rs"]
mod relation;
#[path = "src/run.rs"]
mod run;
#[path = "src/source.rs"]
mod source;
#[path = "src/complete.rs"]
mod complete;
#[path = "src/stop.rs"]
mod stop;
#[path = "src/trace.rs"]
mod trace;
#[path = "src/vm.rs"]
mod vm;
#[path = "src/watch.rs"]
mod watch;
#[path = "src/world.rs"]
mod world;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src");
    println!("cargo:rerun-if-changed=stdlib");
    println!("cargo:rerun-if-changed=Cargo.lock");
    println!("cargo:rustc-cfg=has_images");
    // Another compiler can write and read images in another way
    let mut files = vec!["build.rs".into(), "Cargo.lock".into()];
    for folder in ["src", "stdlib"] {
        files.extend(std::fs::read_dir(folder).unwrap().map(|file| file.unwrap().path()));
    }
    files.sort();
    let all: Vec<u8> = files.iter().flat_map(|file: &std::path::PathBuf| std::fs::read(file).unwrap()).collect();
    println!("cargo:rustc-env=CA_BUILD={:016x}", library::hash(&all));
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    // As deep as the main thread of the program itself can go, or deeper
    let making = std::thread::Builder::new().stack_size(64 << 20).spawn(move || {
        for file in library::WHOLE {
            let image = library::image(file).unwrap_or_else(|why| {
                // It still works, though not as fast
                println!("cargo:warning={file} has a mistake in it, so every story will read it from source: {}", why.replace('\n', " "));
                Vec::new()
            });
            std::fs::write(out.join(format!("{file}.image")), image).unwrap();
        }
    });
    making.unwrap().join().unwrap();
}
