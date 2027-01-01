//! Which patterns of a group could match where a symbol is, so that the
//! matcher needn't try the rest: nearly all of them begin with some other
//! word. This only ever leaves out what couldn't match, and the matcher does
//! without it to say what is wrong with a line.

use crate::matcher::plural_of;
use crate::pattern::{char_of, is_word, lower};
use crate::vm::Vm;
use crate::world::*;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};
use std::rc::Rc;
use std::sync::OnceLock;

/// A hasher for small keys that nobody would choose to be awkward.
#[derive(Default)]
pub struct Quick(u64);

impl Hasher for Quick {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        bytes.iter().for_each(|b| self.write_u64(*b as u64));
    }

    fn write_u64(&mut self, n: u64) {
        self.0 = (self.0.rotate_left(5) ^ n).wrapping_mul(0x517c_c1b7_2722_0a95);
        // The low bits choose the place, and multiplying only mixes upward
        self.0 ^= self.0 >> 32;
    }

    fn write_usize(&mut self, n: usize) {
        self.write_u64(n as u64);
    }

    fn write_i32(&mut self, n: i32) {
        self.write_u64(n as u32 as u64);
    }
}

pub type QuickMap<K, V> = HashMap<K, V, BuildHasherDefault<Quick>>;
pub type QuickSet<K> = HashSet<K, BuildHasherDefault<Quick>>;

/// The name of the group nearly everything is in, looked up once.
pub fn phrase() -> &'static Name {
    static NAME: OnceLock<Name> = OnceLock::new();
    NAME.get_or_init(|| "phrase".into())
}

/// Stands for the end of the stream, which no symbol is.
pub const END: Sym = Sym::MAX;

/// What something could begin with, in lower case.
#[derive(Clone, Default)]
pub struct First {
    any: bool,
    word: bool,
    digit: bool,
    /// A metacharacter, which may stand for a value.
    meta: bool,
    syms: Vec<Sym>,
}

impl First {
    fn any() -> First {
        First { any: true, ..First::default() }
    }

    pub fn has(&self, sym: Sym) -> bool {
        self.any
            || (sym != END
                && ((self.word && is_word(sym))
                    || (self.digit && char_of(sym).is_some_and(|c| c.is_ascii_digit()))
                    || (self.meta && sym < 0)
                    || self.syms.contains(&sym)))
    }

    fn add(&mut self, other: First) {
        self.any |= other.any;
        self.word |= other.word;
        self.digit |= other.digit;
        self.meta |= other.meta;
        for sym in other.syms {
            if !self.syms.contains(&sym) {
                self.syms.push(sym);
            }
        }
    }

    /// `inside` is the groups this is being worked out for.
    fn of_elem(vm: &Vm, elem: Option<&Elem>, inside: &mut Vec<Name>) -> First {
        let mut first = First::default();
        match elem {
            Some(Elem::Literal(text)) => {
                first.syms.push(text[0]);
                first.syms.extend(plural_of(text).and_then(|p| p.chars().next()).map(|c| c as Sym));
            }
            Some(Elem::Either(choices)) => first.syms.extend(choices.iter().map(|c| c[0])),
            Some(Elem::Meta(sym)) => first.syms.push(*sym),
            Some(Elem::Hole { kind, .. }) => match kind {
                Kind::Group { group, many: false, each: false, its: false, becoming: false, past: false, whose: false, denied: false, .. } => {
                    return First::of_group(vm, group, inside);
                }
                Kind::Doing | Kind::Does | Kind::Do | Kind::Done | Kind::Word | Kind::Naming | Kind::Fresh => first.word = true,
                Kind::Variable | Kind::Property | Kind::Class | Kind::Prefixed => first.word = true,
                Kind::Digits => first.digit = true,
                Kind::Symbol => first.meta = true,
                // Some of these can be nothing at all
                _ => first.any = true,
            },
            Some(Elem::Space) | None => first.any = true,
        }
        first
    }

    fn of_group(vm: &Vm, group: &Name, inside: &mut Vec<Name>) -> First {
        // Whatever one inside itself could begin with is being added already
        if inside.contains(group) {
            return First::default();
        }
        if group == phrase() || vm.world.scopes.contains_key(group) {
            return First::any();
        }
        let Some(defs) = vm.world.groups.get(group) else {
            // Looking in one that shouldn't be empty is how that is found
            return if vm.known_group(group) { First::default() } else { First::any() };
        };
        inside.push(*group);
        let mut first = First::default();
        for index in defs {
            first.add(First::of_elem(vm, vm.world.defs[*index].elems.first(), inside));
            if first.any {
                break;
            }
        }
        inside.pop();
        first
    }
}

/// Which characters some text has, as one bit each. Several share a bit, so
/// this can say that text lacks a word, but not that it has it.
pub fn letters(text: &[Sym]) -> u64 {
    text.iter().fold(0, |bits, sym| bits | 1 << (sym & 63))
}

/// A word that a pattern can't match without.
pub struct Need {
    pub word: Name,
    pub text: Vec<Sym>,
    pub letters: u64,
}

/// A pattern, as the matcher goes through them.
pub struct Head {
    pub index: usize,
    pub def: Rc<Def>,
    /// What has to be somewhere after its first element.
    pub needs: Vec<Need>,
    first: First,
    /// Whether that is for after a space.
    spaced: bool,
}

impl Head {
    fn new(vm: &Vm, index: usize, growing: bool) -> Head {
        let def = vm.world.defs[index].clone();
        let spaced = growing && def.elems.get(1) == Some(&Elem::Space);
        let first = First::of_elem(vm, def.elems.get(growing as usize + spaced as usize), &mut Vec::new());
        let needs = def.elems.iter().skip(1).filter_map(|elem| match elem {
            // One with a plural could be written another way
            Elem::Literal(text) if plural_of(text).is_none() => Some(Need {
                word: text.iter().filter_map(|c| char_of(*c)).collect::<String>().into(),
                text: text.clone(),
                letters: letters(text),
            }),
            _ => None,
        });
        Head { index, needs: needs.collect(), first, spaced, def }
    }
}

pub type Several = Rc<Vec<Rc<Head>>>;

/// A group's patterns, sorted out for matching.
pub struct Heads {
    pub first: First,
    /// Those that don't begin with a hole of the group itself.
    pub plain: Several,
    /// Those that do, which are grown from readings already found. What
    /// they begin with is what follows that hole.
    pub growing: Several,
    starting: RefCell<QuickMap<Sym, Several>>,
    following: RefCell<QuickMap<(Sym, Sym), Several>>,
}

impl Heads {
    fn new(vm: &Vm, group: &Name) -> Heads {
        let own = |index: &usize| matches!(vm.world.defs[*index].elems.first(), Some(Elem::Hole { kind: Kind::Group { group: g, many: false, its: false, becoming: false, past: false, whose: false, denied: false, .. }, .. }) if g == group);
        let (growing, plain): (Vec<usize>, Vec<usize>) = vm.world.groups.get(group).into_iter().flatten().partition(|i| own(i));
        let heads = |indices: Vec<usize>, growing| Rc::new(indices.into_iter().map(|i| Rc::new(Head::new(vm, i, growing))).collect::<Vec<_>>());
        Heads {
            first: First::of_group(vm, group, &mut Vec::new()),
            plain: heads(plain, false),
            growing: heads(growing, true),
            starting: Default::default(),
            following: Default::default(),
        }
    }

    /// The plain ones that could begin with a symbol, in order.
    pub fn starting(&self, sym: Sym) -> Several {
        let sym = lower(sym);
        let pick = || Rc::new(self.plain.iter().filter(|head| head.first.has(sym)).cloned().collect());
        self.starting.borrow_mut().entry(sym).or_insert_with(pick).clone()
    }

    /// The growing ones that could go on with a symbol, or with the one that
    /// comes after any space.
    pub fn following(&self, next: Sym, after_space: Sym) -> Several {
        let (next, after_space) = (lower(next), lower(after_space));
        let could = |head: &&Rc<Head>| head.first.has(if head.spaced { after_space } else { next });
        let pick = || Rc::new(self.growing.iter().filter(could).cloned().collect());
        self.following.borrow_mut().entry((next, after_space)).or_insert_with(pick).clone()
    }
}

impl Vm {
    /// Forgotten whenever a pattern is added.
    pub(crate) fn heads(&mut self, group: &Name) -> Rc<Heads> {
        if let Some(known) = self.heads.get(group) {
            return known.clone();
        }
        let heads = Rc::new(Heads::new(self, group));
        self.heads.insert(*group, heads.clone());
        heads
    }
}
