//! Relations: pairs of properties that say the same thing from each end, as
//! location and contents do. Whatever changes one end goes through here, so
//! that the other always agrees, and so that no more things are related than
//! there can be: where there is only room for one, the older link goes. A
//! link can carry a value, which goes when it does.

use crate::english;
use crate::source::in_library;
use crate::vm::{fault, Outcome, Signal, Vm};
use crate::watch::Read;
use crate::world::*;
use std::collections::{BTreeSet, HashSet};
use std::rc::Rc;

impl Vm {
    /// Make two properties a relation, and give the inverse. With none it is
    /// made one that can't be named, since links have to be found from both
    /// ends.
    pub(crate) fn declare_relation(&mut self, one: u32, inverse: Option<u32>, many: [bool; 2], loops: bool) -> Outcome {
        let name = |vm: &Vm, id: u32| vm.world.key_name(id).to_string();
        if let Some((relation, 0)) = self.world.relation(one) {
            let same = inverse.map_or_else(|| !self.world.names.contains_key(&name(self, relation.ends[1])), |id| id == relation.ends[1]);
            if same && relation.many == many && relation.loops == loops {
                return Ok(Value::Property(relation.ends[1]));
            }
        }
        let has = |vm: &Vm, id: u32| -> Vec<u32> {
            let all = vm.world.objects.iter().enumerate();
            all.filter(|(_, o)| o.props.contains_key(&id)).map(|(index, _)| index as u32).collect()
        };
        for id in [Some(one), inverse].into_iter().flatten() {
            if self.world.relation(id).is_some() {
                return fault(format!("{} is already in a relation, or has an inverse", name(self, id)));
            }
            if id < OBJECT_KEYS && !has(self, id).is_empty() {
                return fault(format!("say what {} relates, or is the inverse of, before giving it to anything", name(self, id)));
            }
        }
        if inverse == Some(one) {
            if many[0] != many[1] {
                return fault(format!("{} can't be undirected, since that needs both ends to be the same", name(self, one)));
            }
            if !loops {
                return fault(format!("{} can't be undirected and without loops, since every link in it goes both ways", name(self, one)));
            }
        }
        // A thing can be used as a key before it is said to be a direction
        let mut before = Vec::new();
        for object in if one >= OBJECT_KEYS { has(self, one) } else { Vec::new() } {
            before.extend(self.world.object_mut(object).props.remove(&one).map(|value| (object, value)));
        }
        let inverse = inverse.unwrap_or_else(|| {
            let unnamed = format!("inverse of {}", name(self, one));
            Rc::make_mut(&mut self.world.properties).push(unnamed);
            self.world.properties.len() as u32 - 1
        });
        Rc::make_mut(&mut self.world.relations).push(Relation { ends: [one, inverse], many, loops });
        for (object, value) in before {
            self.set_related(object, one, value)?;
        }
        Ok(Value::Property(inverse))
    }

    /// Why some words can't be a relation's verb, if the library joins two
    /// things with them. With `to on means wearing`, `perform the act by Bob
    /// on the lamp` would ask whether Bob is wearing the lamp, and nothing
    /// would say so.
    pub(crate) fn insane(&self, verb: &str) -> Option<String> {
        // Has and contains can be, since they only come where a verb does.
        // They are the forms that go with she, unless it's one of to be
        let plural = english::plural_verb(verb);
        if plural != verb && !["are", "were"].contains(&plural.split(' ').next()?) {
            return None;
        }
        let words: Vec<Vec<Sym>> = verb.split(' ').map(chars).collect();
        let is_word = |elem: &Elem, word: &Vec<Sym>| match elem {
            Elem::Literal(text) => text == word,
            Elem::Either(choices) => choices.contains(word),
            _ => false,
        };
        let is_all = |elems: &[Elem]| {
            // Every other one is a space
            elems.len() == words.len() * 2 - 1 && elems.iter().step_by(2).zip(&words).all(|(e, w)| is_word(e, w)) && elems.iter().skip(1).step_by(2).all(|e| *e == Elem::Space)
        };
        let joins = |def: &Def| {
            def.elems.windows(words.len() * 2 + 3).any(|part| match part {
                [Elem::Hole { .. }, Elem::Space, middle @ .., Elem::Space, Elem::Hole { .. }] => is_all(middle),
                _ => false,
            })
        };
        let in_group = |group: &str| self.world.groups.get(&Name::from(group)).into_iter().flatten().map(|i| &self.world.defs[*i]).filter(|def| in_library(&def.file));
        let why = match in_group("phrase").find(|def| joins(def)) {
            Some(def) => format!("the library already joins things with it, as in \"{}\"", def.head),
            None => in_group("preposition").find(|def| is_all(&def.elems)).map(|_| "it already goes between the things a command is about".to_string())?,
        };
        Some(format!("insane request: \"{verb}\" can't be a verb, since {why}"))
    }

    /// Check that a thing can have a property. While a story is compiled,
    /// what it is may not have been said yet, so that is left for the end.
    pub(crate) fn fits(&mut self, object: u32, property: u32) -> Result<(), Signal> {
        let Some(why) = self.world.misfit(object, property) else { return Ok(()) };
        match &mut self.unfit {
            Some(unfit) => {
                unfit.push((String::new(), 0, object, property));
                Ok(())
            }
            None => fault(why),
        }
    }

    /// Set a property that is in a relation, and bring the other end up to
    /// date. One that holds a list keeps the links that are in both the old
    /// and the new.
    pub(crate) fn set_related(&mut self, object: u32, key: u32, value: Value) -> Result<(), Signal> {
        let Some((relation, end)) = self.world.relation(key) else { return Ok(()) };
        let relation = relation.clone();
        let back = relation.ends[1 - end];
        if object == NOBODY {
            return fault("nothing has no properties");
        }
        let name = self.world.key_name(key).to_string();
        let wanted: Vec<u32> = match (value, relation.many[end]) {
            (Value::Nothing, _) => Vec::new(),
            (Value::Object(id), false) => vec![id],
            (Value::List(items), true) => {
                let things = items.iter().map(|item| if let Value::Object(id) = item { Some(*id) } else { None });
                match things.collect() {
                    Some(things) => things,
                    None => return fault(format!("{name} is in a relation, so it can only have things in it")),
                }
            }
            (_, false) => return fault(format!("{name} is in a relation, so it can only be a thing or nothing")),
            (_, true) => return fault(format!("{name} is in a relation, so it can only be a list of things. To add one, say: add x to y's {name}")),
        };
        let old = self.world.related(object, key);
        let (before, after): (HashSet<u32>, HashSet<u32>) = (old.iter().copied().collect(), wanted.iter().copied().collect());
        let gone: Vec<u32> = old.into_iter().filter(|id| !after.contains(id)).collect();
        let mut met = before;
        // The latest is first in a list, so these go in from the last
        let mut new: Vec<u32> = wanted.into_iter().filter(|id| met.insert(*id)).collect();
        new.reverse();
        if gone.is_empty() && new.is_empty() {
            return Ok(());
        }
        for &other in &new {
            self.fits(other, back)?;
            if !relation.loops {
                let (from, to) = if end == 0 { (object, other) } else { (other, object) };
                self.no_loop(from, to, relation.ends[0])?;
            }
        }
        self.before_change()?;
        let mut touched = Vec::new();
        for other in gone {
            self.unlink(object, other, &relation, end, &mut touched);
        }
        for other in new {
            if !relation.many[1 - end] {
                for last in self.world.related(other, back) {
                    self.unlink(last, other, &relation, end, &mut touched);
                }
            }
            self.link(object, key, other, relation.many[end]);
            if (object, key) != (other, back) {
                self.link(other, back, object, relation.many[1 - end]);
            }
            touched.extend([Read::Property(object, key), Read::Property(other, back)]);
        }
        self.all_changed(touched)
    }

    fn all_changed(&mut self, touched: Vec<Read>) -> Result<(), Signal> {
        let mut told = BTreeSet::new();
        for read in touched {
            if told.insert(read) {
                self.changed(read)?;
            }
        }
        Ok(())
    }

    /// Whether a link would lead back to where it begins, which is an error
    /// where that is asked for.
    fn no_loop(&self, from: u32, to: u32, key: u32) -> Result<(), Signal> {
        let mut met = HashSet::new();
        let mut left = vec![to];
        while let Some(at) = left.pop() {
            if at == from {
                let thing = &self.world.objects[from as usize];
                let the = if thing.proper { "" } else { "the " };
                return fault(format!("{the}{}'s {} can't lead back to itself", thing.name, self.world.key_name(key)));
            }
            if met.insert(at) {
                left.extend(self.world.related(at, key));
            }
        }
        Ok(())
    }

    fn link(&mut self, object: u32, key: u32, other: u32, many: bool) {
        let playing = self.world.watching;
        let props = &mut self.world.object_mut(object).props;
        if !many {
            props.insert(key, Value::Object(other));
            return;
        }
        if let Value::List(items) = props.entry(key).or_insert_with(|| Value::List(Default::default())) {
            let items = Rc::make_mut(items);
            if playing {
                items.push_front(Value::Object(other));
            } else {
                // Until play begins, in the order they were written
                let at = items.partition_point(|item| matches!(item, Value::Object(id) if *id < other));
                items.insert(at, Value::Object(other));
            }
        }
    }

    /// Take away the link that a thing has to another from one end.
    fn unlink(&mut self, object: u32, other: u32, relation: &Relation, end: usize, touched: &mut Vec<Read>) {
        let (key, back) = (relation.ends[end], relation.ends[1 - end]);
        for (object, key, other) in [(object, key, other), (other, back, object)] {
            let props = &mut self.world.object_mut(object).props;
            match props.get_mut(&key) {
                Some(Value::List(items)) => {
                    let items = Rc::make_mut(items);
                    if let Some(at) = items.iter().position(|item| *item == Value::Object(other)) {
                        items.remove(at);
                    }
                }
                Some(value) if *value == Value::Object(other) => {
                    props.remove(&key);
                }
                _ => {}
            }
            touched.push(Read::Property(object, key));
        }
        let (from, to) = if end == 0 { (object, other) } else { (other, object) };
        for (from, key, to) in ways_round(relation, from, to) {
            if self.world.links.contains_key(&(from, key, to)) {
                Rc::make_mut(&mut self.world.links).remove(&(from, key, to));
                touched.push(Read::Links(from));
            }
        }
    }

    // What links carry

    /// The place of what a link carries, named from either end.
    pub(crate) fn link_place(&self, from: u32, key: u32, to: u32) -> Result<Place, Signal> {
        match self.world.relation(key) {
            Some((_, 0)) => Ok(Place::Link(from, key, to)),
            Some((relation, _)) => Ok(Place::Link(to, relation.ends[0], from)),
            None => fault(format!("{} isn't a relation, so there are no links by it", self.world.key_name(key))),
        }
    }

    pub(crate) fn set_link(&mut self, from: u32, key: u32, to: u32, value: Value) -> Result<(), Signal> {
        let linked = from != NOBODY && self.world.related(from, key).contains(&to);
        let Some(relation) = self.world.relation(key).filter(|_| linked).map(|(relation, _)| relation.clone()) else {
            return fault("those have no link between them, so there is nothing to carry this");
        };
        self.before_change()?;
        let ways = ways_round(&relation, from, to);
        let links = Rc::make_mut(&mut self.world.links);
        for way in &ways {
            match &value {
                Value::Nothing => links.remove(way),
                value => links.insert(*way, value.clone()),
            };
        }
        self.all_changed(ways.iter().map(|(from, ..)| Read::Links(*from)).collect())
    }
}

/// What a link is kept under: once, or both ways round if it is undirected.
fn ways_round(relation: &Relation, from: u32, to: u32) -> Vec<(u32, u32, u32)> {
    let key = relation.ends[0];
    let mut ways = vec![(from, key, to)];
    if relation.ends[1] == key && from != to {
        ways.push((to, key, from));
    }
    ways
}
