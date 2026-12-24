//! The cheapest way from one thing to another along links, by Dijkstra's
//! algorithm. What a link costs is asked of the story, once at most for each
//! link in each direction.

use crate::vm::{fault, Mode, Outcome, Vm};
use crate::world::*;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};

impl Vm {
    /// A list of the cost and the steps, or nothing if there is no way. A
    /// step is a list of the relation it is by and the thing it comes to.
    /// `cost` is run with `it` as a list of the relation, the thing a link is
    /// from and the thing it is to.
    pub(crate) fn path(&mut self, from: u32, to: u32, by: &[u32], cost: &Value) -> Outcome {
        for key in by {
            if self.world.relation(*key).is_none() {
                return fault(format!("{} isn't a relation, so there are no paths by it", self.world.key_name(*key)));
            }
        }
        let name = |key: u32| key.checked_sub(OBJECT_KEYS).map_or(Value::Property(key), Value::Object);
        // The least each has cost so far, and the link that was by
        let mut best: HashMap<u32, (i64, u32, u32)> = HashMap::from([(from, (0, from, 0))]);
        let mut done = HashSet::new();
        // Of those that cost the same, the first come to goes first, so that
        // the answer is always the same one
        let mut order = 0u64;
        let mut left = BinaryHeap::from([Reverse((0i64, order, from))]);
        while let Some(Reverse((spent, _, here))) = left.pop() {
            if !done.insert(here) {
                continue;
            }
            if here == to {
                let mut steps = Vec::new();
                let mut at = to;
                while at != from {
                    let (_, last, key) = best[&at];
                    steps.push(Value::list(vec![name(key), Value::Object(at)]));
                    at = last;
                }
                steps.reverse();
                return Ok(Value::list(vec![Value::Number(spent), Value::list(steps)]));
            }
            for &key in by {
                self.looked_up(here, Some(key));
                for there in self.world.related(here, key) {
                    if done.contains(&there) {
                        continue;
                    }
                    let link = Value::list(vec![name(key), Value::Object(here), Value::Object(there)]);
                    let more = match self.run_about(link, cost.clone(), Mode::Evaluate)? {
                        Value::Nothing | Value::Bool(false) => continue,
                        Value::Number(more) if more >= 0 => more,
                        Value::Number(_) => return fault("what a link costs can't be less than 0"),
                        _ => return fault("what a link costs has to be a number, or nothing if there is no way along it"),
                    };
                    let Some(total) = spent.checked_add(more) else { return fault("this path costs too much to count") };
                    if best.get(&there).is_none_or(|(least, ..)| total < *least) {
                        best.insert(there, (total, here, key));
                        order += 1;
                        left.push(Reverse((total, order, there)));
                    }
                }
            }
        }
        Ok(Value::Nothing)
    }
}
