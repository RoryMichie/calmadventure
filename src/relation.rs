//! Relations: pairs of properties that say the same thing from each end, as
//! location and contents do. Whatever changes one end goes through here, so
//! that the other always agrees, and so that no more things are related than
//! there can be: where there is only room for one, the older link goes.

use crate::vm::{fault, Outcome, Signal, Vm};
use crate::watch::Read;
use crate::world::*;
use std::collections::HashSet;
use std::rc::Rc;

impl Vm {
    /// Make two properties a relation, and give the inverse. With none it is
    /// made one that can't be named, since links have to be found from both
    /// ends.
    pub(crate) fn declare_relation(&mut self, one: u32, inverse: Option<u32>, many: [bool; 2], loops: bool) -> Outcome {
        let name = |vm: &Vm, id: u32| vm.world.properties[id as usize].clone();
        if let Some((relation, 0)) = self.world.relation(one) {
            let same = inverse.map_or_else(|| !self.world.names.contains_key(&name(self, relation.ends[1])), |id| id == relation.ends[1]);
            if same && relation.many == many && relation.loops == loops {
                return Ok(Value::Property(relation.ends[1]));
            }
        }
        for id in [Some(one), inverse].into_iter().flatten() {
            if self.world.relation(id).is_some() {
                return fault(format!("{} is already in a relation, or has an inverse", name(self, id)));
            }
            if self.world.objects.iter().any(|o| o.props.contains_key(&id)) {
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
        let inverse = inverse.unwrap_or_else(|| {
            let unnamed = format!("inverse of {}", name(self, one));
            Rc::make_mut(&mut self.world.properties).push(unnamed);
            self.world.properties.len() as u32 - 1
        });
        Rc::make_mut(&mut self.world.relations).push(Relation { ends: [one, inverse], many, loops });
        Ok(Value::Property(inverse))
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
        let name = self.world.properties[key as usize].clone();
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
            self.unlink(object, key, other, back, &mut touched);
        }
        for other in new {
            if !relation.many[1 - end] {
                for last in self.world.related(other, back) {
                    self.unlink(last, key, other, back, &mut touched);
                }
            }
            self.link(object, key, other, relation.many[end]);
            if (object, key) != (other, back) {
                self.link(other, back, object, relation.many[1 - end]);
            }
            touched.extend([(object, key), (other, back)]);
        }
        let mut told = HashSet::new();
        for (object, key) in touched {
            if told.insert((object, key)) {
                self.changed(Read::Property(object, key))?;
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
                return fault(format!("{the}{}'s {} can't lead back to itself", thing.name, self.world.properties[key as usize]));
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

    fn unlink(&mut self, object: u32, key: u32, other: u32, back: u32, touched: &mut Vec<(u32, u32)>) {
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
            touched.push((object, key));
        }
    }
}
