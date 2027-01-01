//! The standard library as it is once it has been read, so that a story
//! needn't have it read again.
//!
//! A story that begins with `use stdlib.cai` always has the same world
//! after that line, so an image has that world. Most of the library's
//! bodies are only matched later, when they are wanted, and by then the
//! story has patterns and names of its own that could be used in them. An
//! image has what each body comes to without a story, and that is only used
//! while nothing the story has added could be in the body: every pattern
//! needs its words to be there, and every name its own. A body that anything
//! could have changed is matched as it always was.
//!
//! What a body comes to can depend on nothing else. Those that asked a
//! guard or looked in a scope, or that made a variable or a memory, aren't
//! kept.

use crate::english;
use crate::file::Shelf;
use crate::heads::letters;
use crate::matcher::{calls, plural_of};
use crate::pattern::{char_of, lower};
use crate::source::LIBRARY;
use crate::vm::{Vm, RELATING};
use crate::world::*;
use serde::{Deserialize, Serialize};
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Mutex;

/// The files a story begins with. The others are only parts of these.
pub const WHOLE: [&str; 2] = ["stdlib.cai", "ministdlib.cai"];

/// The image of each, which `build.rs` makes with `image`. It has this
/// module too, but no images yet. One that couldn't be made is empty.
#[cfg(has_images)]
static IMAGES: [&[u8]; 2] = [
    include_bytes!(concat!(env!("OUT_DIR"), "/stdlib.cai.image")),
    include_bytes!(concat!(env!("OUT_DIR"), "/ministdlib.cai.image")),
];
#[cfg(not(has_images))]
static IMAGES: [&[u8]; 2] = [&[], &[]];

fn find(file: &str) -> Option<&'static [u8]> {
    let index = WHOLE.iter().position(|name| name.eq_ignore_ascii_case(file))?;
    Some(IMAGES[index]).filter(|image| !image.is_empty())
}

/// What the file of an image begins with, so that nothing else is ever
/// written over.
const MAGIC: &[u8] = b"CalmAdventure library image\n";

/// Which build of the program this is. An image is only any good to the one
/// that made it.
const BUILD: Option<&str> = option_env!("CA_BUILD");

/// A file that was looked for while a library was read, from where the
/// library is, and a hash of it if it was there.
type Source = (String, Option<u64>);

pub(crate) fn hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ *byte as u64).wrapping_mul(0x0000_0100_0000_01b3))
}

/// The same for the text of a file, however its lines end.
pub(crate) fn hash_text(text: &str) -> u64 {
    hash(plain(text).as_bytes())
}

/// Text as it is read, without what an editor may have put in it.
fn plain(text: &str) -> String {
    text.strip_prefix('\u{feff}').unwrap_or(text).replace("\r\n", "\n")
}

/// What is in the file of an image, if it was made by this build from the
/// files as they are now, which `read` gives.
fn current<'a>(bytes: &'a [u8], dir: &Path, read: impl Fn(&Path) -> Option<String>) -> Option<&'a [u8]> {
    let (build, rest): (&str, _) = postcard::take_from_bytes(bytes.strip_prefix(MAGIC)?).ok()?;
    if Some(build) != BUILD {
        return None;
    }
    let (sources, image): (Vec<Source>, &[u8]) = postcard::from_bytes(rest).ok()?;
    let is_same = |(name, was): &Source| read(&dir.join(name)).map(|text| hash_text(&text)) == *was;
    sources.iter().all(is_same).then_some(image)
}

/// The files that an image was made from, and not those that weren't there.
fn made_from(bytes: &[u8]) -> Option<Vec<String>> {
    let (_, rest): (&str, _) = postcard::take_from_bytes(bytes.strip_prefix(MAGIC)?).ok()?;
    let (sources, _): (Vec<Source>, _) = postcard::take_from_bytes(rest).ok()?;
    Some(sources.into_iter().filter(|(_, hash)| hash.is_some()).map(|(name, _)| name).collect())
}

/// The file of an image. Each that is read stays, as a story can have it for
/// as long as it likes, so one that is the same as before is the one there was.
fn held(path: &Path) -> Option<&'static [u8]> {
    static HELD: Mutex<BTreeMap<PathBuf, &'static [u8]>> = Mutex::new(BTreeMap::new());
    let bytes = std::fs::read(path).ok().filter(|bytes| bytes.starts_with(MAGIC))?;
    let mut all = HELD.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(known) = all.get(path).filter(|known| ***known == *bytes) {
        return Some(known);
    }
    let bytes: &'static [u8] = bytes.leak();
    all.insert(path.to_path_buf(), bytes);
    Some(bytes)
}

/// What came of asking for an image.
#[derive(Debug, PartialEq)]
pub enum Made {
    Written(PathBuf),
    /// Nothing has changed since this one was made.
    Current(PathBuf),
    /// It is one of the program's own libraries, whose image is in it.
    Included,
}

/// Write the image of a library beside it, for stories that use it, if it
/// needs one. The library can be the standard one, if some of its files in
/// that folder are to be used in place of the usual ones.
pub fn write_image(library: &Path) -> Result<Made, String> {
    let to = library.with_extension("image");
    let dir = library.parent().map(Path::to_path_buf).unwrap_or_default();
    let file = library.file_name().ok_or("that isn't a file")?.to_string_lossy();
    let mut vm = Vm::default();
    vm.dir = dir.clone();
    if vm.included(&file).is_some() {
        return Ok(Made::Included);
    }
    if let Ok(bytes) = std::fs::read(&to) {
        if !bytes.starts_with(MAGIC) {
            return Err(format!("{} is something else, so I won't write over it", to.display()));
        }
        if current(&bytes, &dir, |path| vm.beside(path)).is_some() {
            return Ok(Made::Current(to));
        }
    }
    vm.sources = Some(Vec::new());
    let image = make(&mut vm, &file)?;
    let sources = vm.sources.take().unwrap_or_default().into_iter();
    let sources: Vec<Source> = sources.map(|(path, hash)| (path.strip_prefix(&dir).unwrap_or(&path).to_string_lossy().to_string(), hash)).collect();
    let mut bytes = MAGIC.to_vec();
    let build = BUILD.ok_or("this build has no number")?;
    bytes.extend(postcard::to_stdvec(&(build, sources, image)).map_err(|e| e.to_string())?);
    // Another story may be reading the one there is
    let part = to.with_extension(format!("image-{}", std::process::id()));
    let written = std::fs::write(&part, bytes).and_then(|_| std::fs::rename(&part, &to));
    if let Err(why) = written {
        std::fs::remove_file(&part).ok();
        return Err(format!("{}: {why}", to.display()));
    }
    Ok(Made::Written(to))
}

/// An image, as it is written. What seldom has to be read is left as bytes.
#[derive(Serialize, Deserialize)]
struct Image<'a> {
    #[serde(borrow)]
    metas: Vec<&'a str>,
    #[serde(borrow)]
    names: Vec<&'a str>,
    #[serde(borrow)]
    chunks: Vec<&'a [u8]>,
    /// A `State`.
    #[serde(borrow)]
    state: &'a [u8],
    /// The library's own statements, for when they need checking again.
    #[serde(borrow)]
    statements: &'a [u8],
    /// What each definition's body comes to, or nothing if it isn't kept.
    #[serde(borrow)]
    nodes: Vec<&'a [u8]>,
    /// Those matched before the story had anything to do with it.
    early: Vec<bool>,
    /// The definitions that use each one in what they mean.
    users: Vec<Vec<u32>>,
    /// The groups a body could come to look in.
    #[serde(borrow)]
    groups: Vec<&'a str>,
    /// Each word in the bodies, and whose it is in.
    #[serde(borrow)]
    words: Vec<(&'a str, Vec<u32>)>,
}

#[derive(Serialize, Deserialize)]
struct State {
    world: World,
    unfit: Vec<(String, usize, u32, u32)>,
    next_cell: u64,
    /// What the library said as it was read.
    out: String,
}

/// A story's own view of an image.
pub struct Library {
    image: Image<'static>,
    shelf: Shelf,
    /// Definitions that something added could be used in, and those that
    /// have been replaced.
    touched: RefCell<Vec<bool>>,
    gone: RefCell<Vec<bool>>,
    /// Definitions that are copies of the library's, kept under another
    /// number when there came to be another version of one.
    copies: RefCell<HashMap<usize, usize>>,
    /// Whether anything of the library's means something else now.
    altered: Cell<bool>,
    /// The bodies in lower case, with their letters.
    texts: Vec<(Vec<Sym>, u64)>,
    /// The -ing forms the matcher would look for on meeting each word.
    verbs: OnceCell<BTreeMap<String, Vec<u32>>>,
}

impl std::fmt::Debug for Library {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Library")
    }
}

/// What respelling can write in where the source has something else.
const WRITTEN_IN: &str = "it is its ";

/// The words of some text, in lower case. One with a hyphen is there whole
/// and in parts, since a name can begin after the hyphen.
fn words(text: &str) -> BTreeSet<String> {
    let text = text.to_lowercase();
    let whole = |c: char| !(c.is_alphanumeric() || matches!(c, '_' | '-' | '\''));
    let part = |c: char| !(c.is_alphanumeric() || c == '_');
    text.split(whole).chain(text.split(part)).filter(|w| !w.is_empty()).map(String::from).collect()
}

fn parts(text: &str) -> Vec<String> {
    let part = |c: char| !(c.is_alphanumeric() || c == '_');
    text.to_lowercase().split(part).filter(|w| !w.is_empty()).map(String::from).collect()
}

fn written(text: &[Sym]) -> String {
    text.iter().map(|c| char_of(*c).unwrap_or(' ')).collect()
}

impl Library {
    fn load(bytes: &'static [u8]) -> Option<(Library, State)> {
        let image: Image = postcard::from_bytes(bytes).ok()?;
        let shelf = Shelf::new(&image.names, &image.chunks)?;
        let state: State = shelf.read(image.state)?;
        let texts = state.world.defs.iter().map(|def| match &def.body {
            Body::Source { text, .. } => {
                let text: Vec<Sym> = text.iter().map(|c| lower(*c)).collect();
                let has = letters(&text);
                (text, has)
            }
            _ => Default::default(),
        });
        let texts: Vec<_> = texts.collect();
        let none = vec![false; texts.len()];
        let library = Library {
            image,
            shelf,
            touched: RefCell::new(none.clone()),
            gone: RefCell::new(none),
            copies: RefCell::default(),
            altered: Cell::new(false),
            texts,
            verbs: OnceCell::new(),
        };
        Some((library, state))
    }

    /// The library's number for a definition, if it is still as it was.
    fn own(&self, index: usize) -> Option<usize> {
        if let Some(from) = self.copies.borrow().get(&index) {
            return Some(*from);
        }
        (index < self.texts.len() && !self.gone.borrow()[index]).then_some(index)
    }

    /// Whether what a definition comes to is known.
    pub fn has(&self, index: usize) -> bool {
        self.own(index).is_some_and(|own| !self.image.nodes[own].is_empty() && (self.image.early[own] || !self.touched.borrow()[own]))
    }

    pub fn node(&self, index: usize) -> Option<Rc<Node>> {
        if !self.has(index) {
            return None;
        }
        self.shelf.read(self.image.nodes[self.own(index)?])
    }

    /// A definition has been matched, as what it comes to wasn't known. If
    /// that is what it was, all that uses it is still as it was too.
    pub fn matched(&self, index: usize, node: &Rc<Node>) {
        let Some(own) = self.own(index) else { return };
        let before: Option<Rc<Node>> = self.shelf.read(self.image.nodes[own]);
        if before.as_ref() != Some(node) {
            self.altered.set(true);
        }
    }

    /// Whether a definition has been checked already, and nothing since
    /// could make it wrong.
    pub fn is_checked(&self, index: usize) -> bool {
        !self.altered.get() && index < self.texts.len()
    }

    /// The library's statements, if they need to be checked again.
    pub fn statements(&self) -> Vec<(String, usize, Rc<Node>)> {
        if self.altered.get() { self.shelf.read(self.image.statements).unwrap_or_default() } else { Vec::new() }
    }

    /// These could come to something else now, and so could what uses them,
    /// however far off, as what one gives is part of how others are read.
    /// Something else that only could use one isn't counted, as that would
    /// often be the whole library.
    fn touch(&self, bodies: impl IntoIterator<Item = usize>) {
        let mut touched = self.touched.borrow_mut();
        let mut left: Vec<usize> = bodies.into_iter().collect();
        while let Some(body) = left.pop() {
            if !std::mem::replace(&mut touched[body], true) {
                left.extend(self.image.users[body].iter().map(|user| *user as usize));
            }
        }
    }

    /// The bodies with a word, or with one that has it inside it.
    fn with_word(&self, word: &str) -> &[u32] {
        self.image.words.binary_search_by(|(w, _)| (*w).cmp(word)).map_or(&[], |at| &self.image.words[at].1)
    }

    /// Something can be called this now.
    fn name(&self, name: &str) {
        let mut found: Option<Vec<u32>> = None;
        for part in parts(name) {
            if matches!(&*part, "it" | "is" | "its") {
                continue;
            }
            let with = self.with_word(&part);
            let both = match found {
                Some(found) => found.into_iter().filter(|b| with.contains(b)).collect(),
                None => with.to_vec(),
            };
            if both.is_empty() {
                return;
            }
            found = Some(both);
        }
        match found {
            Some(bodies) => self.touch(bodies.into_iter().map(|b| b as usize)),
            None => self.touch(0..self.texts.len()),
        }
    }

    /// Something can be done by this name now, which source has in several
    /// forms.
    fn verb(&self, name: &str) {
        let verbs = self.verbs.get_or_init(|| {
            let mut verbs: BTreeMap<String, Vec<u32>> = BTreeMap::new();
            for (word, bodies) in &self.image.words {
                let bases = english::bases(word);
                let forms = bases.iter().map(|b| english::gerund(b)).chain(english::gerunds_of_participle(word)).chain([word.to_string(), english::gerund(word)]);
                for form in forms.collect::<BTreeSet<String>>() {
                    verbs.entry(form).or_default().extend(bodies);
                }
            }
            verbs
        });
        let name = name.to_lowercase();
        let first = name.strip_prefix("has ").unwrap_or(&name).split(' ').next().unwrap_or("");
        self.touch(verbs.get(first).into_iter().flatten().map(|b| *b as usize));
    }

    /// Whether some words of a pattern could be in a body.
    fn could_have(&self, body: usize, text: &[Sym]) -> bool {
        let (body, has) = &self.texts[body];
        letters(text) & !has == 0 && body.windows(text.len()).any(|w| w == text)
    }

    /// There is a pattern like this now, or there no longer is.
    fn pattern(&self, def: &Def) {
        if !self.image.groups.contains(&&*def.group) {
            return;
        }
        let always = |text: &[Sym]| plural_of(text).is_some() || WRITTEN_IN.contains(&written(text));
        let could = |body: &usize| def.elems.iter().all(|elem| match elem {
            Elem::Literal(text) => always(text) || self.could_have(*body, text),
            Elem::Either(choices) => choices.iter().any(|text| always(text) || self.could_have(*body, text)),
            Elem::Meta(sym) => self.could_have(*body, &[*sym]),
            Elem::Space | Elem::Hole { .. } => true,
        });
        self.touch((0..self.texts.len()).filter(could));
        // Whether a word is a verb can depend on these, in whatever form
        if RELATING.contains(&&*def.group) {
            self.verb(&english::gerund(def.head.split(' ').next().unwrap_or("")));
        }
    }

    /// Those that use a definition of the library's, and those that use them,
    /// and so on.
    fn all_users(&self, index: usize) -> BTreeSet<usize> {
        let mut found = BTreeSet::new();
        let mut left = vec![index];
        while let Some(users) = left.pop().map(|index| self.image.users.get(index)) {
            left.extend(users.into_iter().flatten().map(|user| *user as usize).filter(|user| found.insert(*user)));
        }
        found
    }

    fn scope(&self, name: &str) {
        if self.image.groups.contains(&name) {
            self.touch(0..self.texts.len());
        }
    }
}

/// These are to be told of everything that a body could come to use.
impl Vm {
    pub(crate) fn adding_name(&self, name: &str) {
        if let Some(library) = &self.world.library {
            library.name(name);
        }
    }

    /// A property there was already is only ever true or false now.
    pub(crate) fn becoming_adjective(&self, name: &str) {
        let Some(library) = &self.world.library else { return };
        library.name(name);
        let using: Vec<usize> = parts(name).first().map_or(&[][..], |word| library.with_word(word)).iter().map(|body| *body as usize).collect();
        let users: BTreeSet<usize> = using.iter().flat_map(|index| library.all_users(*index)).chain(using.iter().copied()).collect();
        for user in users {
            library.pattern(&self.world.defs[user]);
        }
    }

    pub(crate) fn adding_verb(&self, name: &str) {
        if let Some(library) = &self.world.library {
            library.verb(name);
        }
    }

    pub(crate) fn adding_scope(&self, name: &str) {
        if let Some(library) = &self.world.library {
            library.scope(name);
        }
    }

    pub(crate) fn adding_pattern(&self, def: &Def) {
        if let Some(library) = &self.world.library {
            library.pattern(def);
        }
    }

    /// A definition is about to be another.
    pub(crate) fn replacing(&self, index: usize, new: &Def) {
        let Some(library) = &self.world.library else { return };
        // Even if only what it means is different, as that says what it
        // gives, which others are read by
        library.pattern(&self.world.defs[index]);
        library.pattern(new);
        // and what gives what this does, however far off, which is part of
        // how others are read too
        for user in library.all_users(index) {
            library.pattern(&self.world.defs[user]);
        }
        if let Some(gone) = library.gone.borrow_mut().get_mut(index) {
            *gone = true;
            library.altered.set(true);
        }
    }

    /// A definition has been copied to another number.
    pub(crate) fn copied(&self, from: usize, to: usize) {
        let Some(library) = &self.world.library else { return };
        if let Some(own) = library.own(from) {
            library.copies.borrow_mut().insert(to, own);
        }
    }

    /// Give the metacharacters of a library the numbers they have in its
    /// image, if a story seems to use one. The numbers mean nothing, so a
    /// wrong guess does no harm.
    pub(crate) fn expect_library(&mut self, text: &str) {
        fn used(line: &str) -> Option<&str> {
            let line = line.trim_start();
            let is_use = line.get(..4).is_some_and(|word| word.eq_ignore_ascii_case("use "));
            if is_use { line[4..].split("//").next() } else { None }
        }
        let Some(image) = text.lines().find_map(used).and_then(|file| self.find_image(file.trim())).and_then(|bytes| postcard::from_bytes::<Image>(bytes).ok()) else { return };
        let metas: Vec<Meta> = image.metas.iter().map(|m| Meta::Named(m.to_string())).collect();
        if metas.starts_with(&self.world.metas) {
            self.world.metas = Rc::new(metas);
        }
    }

    /// The image in the program of what `use` would read, if that is one of
    /// its own libraries. A folder can have its own version of any part of
    /// one, but a copy that nobody has changed is no different.
    fn included(&self, file: &str) -> Option<&'static [u8]> {
        let path = self.dir.join(file);
        let base = Path::new(file).file_name()?.to_string_lossy();
        let image = find(&base)?;
        // Only the name alone finds the program's own
        if *base != *file && self.beside(&path).is_none() {
            return None;
        }
        let dir = path.parent().unwrap_or(Path::new(""));
        let is_usual = |(name, text): &(&str, &str)| self.beside(&dir.join(name)).is_none_or(|own| plain(&own) == plain(text));
        LIBRARY.iter().all(is_usual).then_some(image)
    }

    /// The image of what `use` would read, if it has one. That is the one in
    /// the program, or a file beside the source. If that file is out of date
    /// it is made again, as someone wanted there to be one.
    fn find_image(&mut self, file: &str) -> Option<&'static [u8]> {
        if let Some(image) = self.included(file) {
            return Some(image);
        }
        let path = self.dir.join(file);
        let to = path.with_extension("image");
        if let Some(known) = self.images.get(&to) {
            return *known;
        }
        let dir = path.parent().unwrap_or(Path::new(""));
        let is_current = |bytes| current(bytes, dir, |path| self.beside(path));
        let image = held(&to).and_then(|bytes| {
            // A mistake in the library is found by reading it from source,
            // and so is what an editor has that isn't saved
            is_current(bytes).or_else(|| is_current(write_image(&path).ok().and_then(|_| held(&to))?))
        });
        self.images.insert(to, image);
        image
    }

    /// An editor wants the text of every file, which an image hasn't got. What
    /// is the program's own it can find for itself.
    fn read_beside(&mut self, file: &str) {
        if self.read.is_none() || self.included(file).is_some() {
            return;
        }
        let path = self.dir.join(file);
        let dir = path.parent().unwrap_or(Path::new(""));
        for source in held(&path.with_extension("image")).and_then(made_from).unwrap_or_default() {
            let source = dir.join(source);
            let Some(text) = self.beside(&source) else { continue };
            let name = source.file_name().unwrap_or_default().to_string_lossy();
            let read = self.read.get_or_insert_default();
            if !read.iter().any(|(known, _)| **known == *name) {
                read.push((name.into(), text.replace("\r\n", "\n").into()));
            }
        }
    }

    /// Take a library from its image, if there is one, and nothing has
    /// come before it.
    pub(crate) fn take_library(&mut self, file: &str) -> bool {
        if !self.fresh || self.without_library {
            return false;
        }
        let Some((library, state)) = self.find_image(file).and_then(Library::load) else { return false };
        // The story may have more of its own after these
        let ours = &self.world.metas;
        if !ours.is_empty() && !ours.starts_with(&state.world.metas) {
            return false;
        }
        let mut world = state.world;
        if !ours.is_empty() {
            world.metas = ours.clone();
        }
        Rc::make_mut(&mut world.seen).extend(self.world.seen.iter());
        world.library = Some(Rc::new(library));
        self.fresh = false;
        self.world = world;
        self.next_cell = state.next_cell;
        self.out.push_str(&state.out);
        self.read_beside(file);
        self.unfit.get_or_insert_default().extend(state.unfit);
        self.heads.clear();
        self.forget_gives();
        self.unfolded.clear();
        self.ordered.clear();
        true
    }
}

/// Every group that reading a phrase could come to look in.
fn reached(world: &World) -> BTreeSet<Name> {
    let mut found = BTreeSet::new();
    let mut left: Vec<Name> = ["phrase", "tail", "declaration", "whitespace", "delimited", "continuing", "string", "pronoun", RELATING[0], RELATING[1]].map(Name::from).to_vec();
    while let Some(group) = left.pop() {
        if !found.insert(group) {
            continue;
        }
        for index in world.groups.get(&group).into_iter().flatten() {
            for elem in &world.defs[*index].elems {
                let Elem::Hole { kind: Kind::Group { group, .. }, .. } = elem else { continue };
                left.extend([*group, format!("{group}-end").into(), format!("all-{group}").into()]);
                left.extend(["everything", "except", "and-more"].map(Name::from));
            }
        }
    }
    found
}

/// Make the image of one of the program's own libraries, or say what is
/// wrong with it.
pub fn image(file: &str) -> Result<Vec<u8>, String> {
    let mut vm = Vm::default();
    vm.only_library = true;
    make(&mut vm, file)
}

fn make(vm: &mut Vm, file: &str) -> Result<Vec<u8>, String> {
    vm.without_library = true;
    vm.begin();
    vm.use_file(file)?;
    let is_named = |m: &Meta| if let Meta::Named(name) = m { Some(name.clone()) } else { None };
    let metas: Option<Vec<String>> = vm.world.metas.iter().map(is_named).collect();
    let metas = metas.ok_or("it makes symbols for values as it is read, which an image can't have")?;
    let count = vm.world.defs.len();
    let early: Vec<bool> = vm.world.defs.iter().map(|def| def.compiled.borrow().is_some()).collect();
    let state = State { world: vm.world.clone(), unfit: vm.unfit.clone().unwrap_or_default(), next_cell: vm.next_cell, out: vm.out.clone() };
    let mut users: Vec<Vec<u32>> = vec![Vec::new(); count];
    let pieces = Shelf::write(|| {
        // Written first, as matching the bodies changes the definitions
        let state = Shelf::piece(&state)?;
        let statements = Shelf::piece(&vm.statements)?;
        let mut nodes: Vec<Vec<u8>> = Vec::new();
        for (index, is_early) in early.iter().copied().enumerate() {
            let def = vm.world.defs[index].clone();
            let mut used = Vec::from_iter(def.when);
            let node = match &def.body {
                Body::Source { .. } => Some(vm.compiled(index).ok()?),
                Body::Versions(versions) => {
                    used.extend(versions);
                    None
                }
                Body::Packet(_) => None,
            };
            if let Some(node) = &node {
                calls(node, &mut used);
            }
            for def in used {
                users.get_mut(def)?.push(index as u32);
            }
            let is_kept = is_early || !vm.unkept.contains(&index);
            nodes.push(match node {
                Some(node) if is_kept => Shelf::piece(&node)?,
                _ => Vec::new(),
            });
        }
        Some((state, statements, nodes))
    });
    vm.finish().map_err(|errors| errors.join("\n"))?;
    let ((state, statements, nodes), names, chunks) = pieces.ok_or("it couldn't be written")?;

    let mut index: BTreeMap<String, Vec<u32>> = BTreeMap::new();
    for (number, def) in vm.world.defs.iter().enumerate().take(count) {
        if let Body::Source { text, .. } = &def.body {
            for word in words(&written(text)) {
                index.entry(word).or_default().push(number as u32);
            }
        }
    }
    let groups = reached(&vm.world);
    postcard::to_stdvec(&Image {
        metas: metas.iter().map(String::as_str).collect(),
        names: names.iter().map(|n| &**n).collect(),
        chunks: chunks.iter().map(Vec::as_slice).collect(),
        state: &state,
        statements: &statements,
        nodes: nodes.iter().map(Vec::as_slice).collect(),
        early,
        users,
        groups: groups.iter().map(|n| &**n).collect(),
        words: index.iter().map(|(word, bodies)| (word.as_str(), bodies.clone())).collect(),
    })
    .map_err(|e| e.to_string())
}

/// How many bodies a file's image has, of how many there are, for tests.
pub fn kept(file: &str) -> Option<(usize, usize)> {
    let image: Image = postcard::from_bytes(find(file)?).ok()?;
    Some((image.nodes.iter().filter(|n| !n.is_empty()).count(), image.nodes.len()))
}
