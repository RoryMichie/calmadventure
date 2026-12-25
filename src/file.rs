//! Story and save files. Both are a `World`, compressed. Names, and the
//! chunks of code that packets are in, are used all over a world, so each
//! is written once in a table, and only its number everywhere else.

use crate::code::{Chunk, ChunkRef};
use crate::name::Name;
use crate::world::World;
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::rc::Rc;

const NAME: &[u8] = b"CalmAdventure ";
/// The number goes up when anything about a file changes, which includes
/// the host calls or their order.
const MAGIC: &[u8] = b"CalmAdventure 21\n";

#[derive(Default)]
struct Tables {
    names: Vec<Name>,
    name_numbers: HashMap<Name, u32>,
    chunks: Vec<ChunkRef>,
    /// Each as bytes. One only refers to those before it.
    written: Vec<Vec<u8>>,
    chunk_numbers: HashMap<*const Chunk, u32>,
    /// The same chunk is sometimes made twice.
    same: HashMap<Vec<u8>, u32>,
}

thread_local! {
    /// The tables of the file being read or written.
    static TABLES: RefCell<Tables> = RefCell::default();
}

fn tables<T>(work: impl FnOnce(&mut Tables) -> T) -> T {
    TABLES.with(|tables| work(&mut tables.borrow_mut()))
}

impl Serialize for Name {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        let number = tables(|t| {
            let next = t.names.len() as u32;
            let number = *t.name_numbers.entry(*self).or_insert(next);
            if number == next {
                t.names.push(*self);
            }
            number
        });
        to.serialize_u32(number)
    }
}

impl<'de> Deserialize<'de> for Name {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Name, D::Error> {
        let number = u32::deserialize(from)?;
        tables(|t| t.names.get(number as usize).copied()).ok_or_else(|| D::Error::custom("a name is missing"))
    }
}

impl Serialize for ChunkRef {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        let place = Rc::as_ptr(&self.0);
        let number = match tables(|t| t.chunk_numbers.get(&place).copied()) {
            Some(number) => number,
            None => {
                // Those in its values are written first
                let bytes = postcard::to_stdvec(&*self.0).map_err(serde::ser::Error::custom)?;
                tables(|t| {
                    let next = t.written.len() as u32;
                    let number = *t.same.entry(bytes.clone()).or_insert(next);
                    if number == next {
                        t.written.push(bytes);
                    }
                    t.chunk_numbers.insert(place, number);
                    number
                })
            }
        };
        to.serialize_u32(number)
    }
}

impl<'de> Deserialize<'de> for ChunkRef {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<ChunkRef, D::Error> {
        let number = u32::deserialize(from)?;
        tables(|t| t.chunks.get(number as usize).cloned()).ok_or_else(|| D::Error::custom("some code is missing"))
    }
}

/// The names and code of several things written apart, so that each can be
/// read when it is wanted.
pub(crate) struct Shelf(RefCell<Tables>);

impl Shelf {
    /// Do some writing with `piece`, and give what all of it needs.
    pub fn write<T>(work: impl FnOnce() -> Option<T>) -> Option<(T, Vec<Name>, Vec<Vec<u8>>)> {
        tables(|t| *t = Tables::default());
        let done = work();
        let used = tables(std::mem::take);
        Some((done?, used.names, used.written))
    }

    pub fn piece<T: Serialize>(value: &T) -> Option<Vec<u8>> {
        postcard::to_stdvec(value).ok()
    }

    pub fn new(names: &[&str], chunks: &[&[u8]]) -> Option<Shelf> {
        let shelf = Shelf(RefCell::new(Tables { names: names.iter().map(|n| Name::from(*n)).collect(), ..Tables::default() }));
        for bytes in chunks {
            let chunk: Chunk = shelf.read(bytes)?;
            shelf.0.borrow_mut().chunks.push(ChunkRef(Rc::new(chunk)));
        }
        Some(shelf)
    }

    pub fn read<'a, T: Deserialize<'a>>(&self, bytes: &'a [u8]) -> Option<T> {
        // Only borrowed, as there are a lot of names
        TABLES.with(|tables| tables.swap(&self.0));
        let value = postcard::from_bytes(bytes).ok();
        TABLES.with(|tables| tables.swap(&self.0));
        value
    }
}

/// How big something is in a file before it is compressed, not counting
/// what goes in the tables.
pub fn size<T: Serialize>(value: &T) -> usize {
    postcard::to_stdvec(value).map_or(0, |bytes| bytes.len())
}

/// A world as it is before it is compressed.
pub fn flat(world: &World) -> Result<Vec<u8>, String> {
    tables(|t| *t = Tables::default());
    let world = postcard::to_stdvec(world);
    let done = tables(std::mem::take);
    let names: Vec<&str> = done.names.iter().map(|n| &**n).collect();
    postcard::to_stdvec(&(names, done.written, world.map_err(|e| e.to_string())?)).map_err(|e| e.to_string())
}

/// Whether two worlds would be saved as the same thing.
pub fn is_same(one: &World, other: &World) -> bool {
    flat(one).is_ok_and(|one| flat(other).is_ok_and(|other| one == other))
}

fn write(world: &World, quality: u32) -> Result<Vec<u8>, String> {
    let mut out = MAGIC.to_vec();
    let mut writer = brotli::CompressorWriter::new(&mut out, 4096, quality, 22);
    writer.write_all(&flat(world)?).map_err(|e| e.to_string())?;
    drop(writer);
    Ok(out)
}

/// A story, as small as it goes.
pub fn write_world(world: &World) -> Result<Vec<u8>, String> {
    write(world, 11)
}

/// A game in progress, which someone is waiting for.
pub fn write_save(world: &World) -> Result<Vec<u8>, String> {
    write(world, 5)
}

pub fn read_world(bytes: &[u8]) -> Result<World, String> {
    let body = bytes.strip_prefix(MAGIC).ok_or(if bytes.starts_with(NAME) {
        "it was made by another version of CalmAdventure"
    } else {
        "it isn't a CalmAdventure file"
    })?;
    let damaged = |e: &dyn std::fmt::Display| format!("it is damaged ({e})");
    let mut flat = Vec::new();
    brotli::Decompressor::new(body, 4096).read_to_end(&mut flat).map_err(|e| damaged(&e))?;
    let (names, chunks, world): (Vec<String>, Vec<Vec<u8>>, Vec<u8>) = postcard::from_bytes(&flat).map_err(|e| damaged(&e))?;
    tables(|t| *t = Tables { names: names.into_iter().map(Name::from).collect(), ..Tables::default() });
    for bytes in chunks {
        let chunk: Chunk = postcard::from_bytes(&bytes).map_err(|e| damaged(&e))?;
        tables(|t| t.chunks.push(ChunkRef(Rc::new(chunk))));
    }
    let world = postcard::from_bytes(&world).map_err(|e| damaged(&e));
    tables(|t| *t = Tables::default());
    world
}
