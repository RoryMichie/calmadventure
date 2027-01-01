//! Running bytecode. `code` says what the instructions are.

use crate::code::*;
use crate::host::HostCall;
use crate::leaving::{catching, exit};
use crate::logic::{self, Term};
use crate::matcher::{find_choice, Matcher};
use crate::pattern::holes;
use crate::trace::Did;
use crate::vm::{fault, Mode, Outcome, Signal, Vm};
use crate::world::*;
use std::rc::Rc;

const MAX_DEPTH: usize = 4000;
const SWEEP_LEAST: usize = 256;

fn wrong(mode: Mode) -> Outcome {
    fault(format!("this {}", mode.wrong()))
}

fn framed(names: Rc<[Name]>, values: Vec<Value>, parent: Env) -> Env {
    Some(Rc::new(Frame { names, values, parent }))
}

impl Vm {
    // Starting to

    /// Run matched code that is in no definition, and so has no holes.
    pub fn eval(&mut self, node: &Node, mode: Mode) -> Outcome {
        match node {
            Node::Object(id) if mode == Mode::Evaluate => Ok(Value::Object(*id)),
            Node::Literal(value) if mode == Mode::Evaluate => Ok(value.clone()),
            Node::Choice { .. } => fault("this could mean more than one thing"),
            node => self.exec(&assemble(node), &mut 0, &None, mode),
        }
    }

    /// Run a packet for its answer.
    pub fn run(&mut self, value: Value) -> Outcome {
        self.run_in(value, Mode::Evaluate)
    }

    pub fn run_in(&mut self, value: Value, mode: Mode) -> Outcome {
        match value {
            Value::Code(code) => self.run_code(&code, None, mode),
            Value::Cell(id) => self.get_in(Place::Cell(id), mode),
            _ if mode == Mode::Retract => wrong(mode),
            value => Ok(value),
        }
    }

    /// Run a packet, with more names for it to know if there are any.
    pub(crate) fn run_code(&mut self, code: &Code, more: Option<(Rc<[Name]>, Vec<Value>)>, mode: Mode) -> Outcome {
        self.deeper()?;
        let mut at = code.at as usize;
        let result = if more.is_none() && code.knowing.is_empty() {
            self.exec(&code.chunk, &mut at, &code.env, mode)
        } else {
            let mut env = code.env.clone();
            if let Some((names, values)) = more {
                env = framed(names, values, env);
            }
            if !code.knowing.is_empty() {
                env = self.knowing(&code.knowing, env);
            }
            self.exec(&code.chunk, &mut at, &env, mode)
        };
        self.depth -= 1;
        result
    }

    /// Go into a call, a packet or a template. Whatever comes back to itself
    /// has to go through one of those.
    pub(crate) fn deeper(&mut self) -> Result<(), Signal> {
        crate::stop::check();
        if self.depth >= MAX_DEPTH {
            return fault("this went too deep; something is probably calling itself for ever");
        }
        self.depth += 1;
        Ok(())
    }

    pub(crate) fn run_with(&mut self, value: &Value, name: &Name, given: Value, mode: Mode) -> Outcome {
        match value {
            Value::Code(code) => self.run_code(code, Some((Rc::new([*name]), vec![given])), mode),
            value => Ok(value.clone()),
        }
    }

    /// A frame of those of some names that `@bind-name` has given to things.
    fn knowing(&self, names: &[Name], parent: Env) -> Env {
        let (names, values): (Vec<Name>, Vec<Value>) = names.iter().filter_map(|n| self.named.get(n).map(|v| (*n, v.clone()))).unzip();
        framed(names.into(), values, parent)
    }

    // Instructions

    /// Run the code at a place, leaving `at` after it. If it stops early,
    /// `at` is left anywhere.
    pub(crate) fn exec(&mut self, chunk: &ChunkRef, at: &mut usize, env: &Env, mode: Mode) -> Outcome {
        if self.trace.is_some() {
            return self.traced(chunk, at, env, mode);
        }
        self.step(chunk, at, env, mode, None)
    }

    #[cold]
    #[inline(never)]
    fn traced(&mut self, chunk: &ChunkRef, at: &mut usize, env: &Env, mode: Mode) -> Outcome {
        let event = self.doing(|| Did::Op(chunk.clone(), *at as u32));
        let result = self.step(chunk, at, env, mode, event);
        self.done(event, &result);
        result
    }

    /// One instruction, and so all it is given. `event` is where it is in
    /// the trace, if there is one. It is in both of those above, so that
    /// play without a trace doesn't pay for there being such a thing.
    #[inline(always)]
    fn step(&mut self, chunk: &ChunkRef, at: &mut usize, env: &Env, mode: Mode, event: Option<usize>) -> Outcome {
        match chunk.byte(at) {
            NOTHING | FALSE | TRUE | NUMBER | VALUE | OBJECT | LIST if mode == Mode::Retract => wrong(mode),
            NOTHING => Ok(Value::Nothing),
            FALSE => Ok(Value::Bool(false)),
            TRUE => Ok(Value::Bool(true)),
            NUMBER => Ok(Value::Number(chunk.signed(at))),
            VALUE => Ok(chunk.values[chunk.count(at)].clone()),
            OBJECT => Ok(Value::Object(chunk.number(at) as u32)),
            VARIABLE => self.get_in(Place::Variable(chunk.number(at) as u32), mode),
            HOLE => {
                let value = local(chunk.name(at), env)?.clone();
                self.run_in(value, mode)
            }
            // What `let` made is only ever handed on as something that asks
            // for it, which keeps it from going
            HELD => {
                let ask = *at;
                *at += 1;
                Ok(match local(chunk.name(at), env)? {
                    Value::Cell(_) => packet(chunk, ask, env),
                    value => value.clone(),
                })
            }
            // A hole passed straight on is the same packet. It may not be
            // one yet, as the h in `for each h in L, h`
            PASSED => {
                let ask = *at;
                *at += 1;
                Ok(match look_up(env, &chunk.name(at)) {
                    None | Some(Value::Cell(_)) => packet(chunk, ask, env),
                    Some(value) => value.clone(),
                })
            }
            PLACE => {
                let name = chunk.name(at);
                match local(name, env)? {
                    Value::Cell(id) => Ok(Value::Place(Place::Cell(*id))),
                    _ => fault(format!("\"{name}\" is what a hole holds here, so it can't be changed")),
                }
            }
            PACKET => {
                let length = chunk.count(at);
                let from = *at;
                *at += length;
                Ok(packet(chunk, from, env))
            }
            // Every line is told, except that the last is the answer where
            // one is wanted
            BLOCK => {
                let count = chunk.count(at);
                if mode == Mode::Retract && count != 1 {
                    return fault(format!("a block {}", mode.wrong()));
                }
                let mut last = Value::Nothing;
                for index in 1..=count {
                    last = self.exec(chunk, at, env, if index == count { mode } else { Mode::Assert })?;
                }
                Ok(last)
            }
            LETS => self.block(chunk, at, env, mode),
            LET => {
                chunk.name(at);
                self.exec(chunk, at, env, Mode::Evaluate)
            }
            LIST => {
                let values = self.all(chunk, at, env)?;
                Ok(Value::list(values))
            }
            KNOWING => {
                let names = chunk.names(at);
                let env = self.knowing(&names, env.clone());
                self.exec(chunk, at, &env, mode)
            }
            DEFERRED => {
                let names = chunk.names(at);
                Ok(match self.exec(chunk, at, env, mode)? {
                    Value::Code(code) => {
                        let knowing = names.into_iter().chain(code.knowing.iter().copied()).collect();
                        Value::Code(Rc::new(Code { knowing, ..(*code).clone() }))
                    }
                    value => value,
                })
            }
            CALL => {
                let def = chunk.count(at);
                let values = self.all(chunk, at, env)?;
                self.call(def, values, mode)
            }
            CHOICE => fault("this could mean more than one thing"),
            AGAIN | LATER => {
                let value = self.exec(chunk, at, env, Mode::Evaluate)?;
                self.run_in(value, mode)
            }
            ONCE => self.exec(chunk, at, env, mode),
            op => {
                let call = HostCall::ALL[(op - HOST) as usize];
                if call.is_form() {
                    return self.form(call, chunk, at, env, mode);
                }
                if !call.can(mode) {
                    return wrong(mode);
                }
                let values = self.all(chunk, at, env)?;
                self.given(event, &values);
                if self.matching > 0 && call.writes() {
                    // What `let` made is no part of the world to anyone else
                    let own = call.changes_place() && matches!(values.first(), Some(Value::Place(Place::Cell(_))));
                    if !own {
                        return fault(format!("@{} would change the world, which can't be done while working out what a line means", call.name()));
                    }
                }
                self.host(call, values, mode)
            }
        }
    }

    /// How many there are, and then each, for its answer.
    fn all(&mut self, chunk: &ChunkRef, at: &mut usize, env: &Env) -> Result<Vec<Value>, Signal> {
        let count = chunk.count(at);
        let mut values = Vec::with_capacity(count);
        // The places of those to run once all have been asked, which there
        // hardly ever are
        let mut later = Vec::new();
        for index in 0..count {
            let is_later = chunk.bytes[*at] == LATER;
            *at += is_later as usize;
            let value = self.exec(chunk, at, env, Mode::Evaluate)?;
            if is_later && matches!(value, Value::Code(_) | Value::Cell(_)) {
                later.push(index);
            }
            values.push(value);
        }
        for index in later {
            values[index] = self.run(values[index].clone())?;
        }
        Ok(values)
    }

    /// A block with names made by `let`. Each is in a frame of its own, for
    /// the statements after.
    fn block(&mut self, chunk: &ChunkRef, at: &mut usize, env: &Env, mode: Mode) -> Outcome {
        let count = chunk.count(at);
        if mode == Mode::Retract && count != 1 {
            return fault(format!("a block {}", mode.wrong()));
        }
        let mut inner = env.clone();
        let mut made = 0;
        let mut result = Ok(Value::Nothing);
        for index in 1..=count {
            result = if chunk.bytes[*at] == LET {
                *at += 1;
                let name = chunk.name(at);
                self.exec(chunk, at, &inner, Mode::Evaluate).map(|value| {
                    let after_last = self.world.cells.last_key_value().map_or(0, |(id, _)| id + 1);
                    let id = self.next_cell.max(after_last);
                    self.next_cell = id + 1;
                    Rc::make_mut(&mut self.world.cells).insert(id, value);
                    inner = framed(Rc::new([name]), vec![Value::Cell(id)], inner.take());
                    made += 1;
                    Value::Nothing
                })
            } else {
                self.exec(chunk, at, &inner, if index == count { mode } else { Mode::Assert })
            };
            if result.is_err() {
                break;
            }
        }
        // A frame that something else has, such as a quote given back, may
        // be asked for its name later
        let mut held = false;
        while made > 0 {
            made -= 1;
            let Some(frame) = inner.take() else { break };
            let Some(Value::Cell(id)) = frame.values.first() else { break };
            let id = *id;
            inner = frame.parent.clone();
            held |= Rc::strong_count(&frame) > 1;
            if held {
                self.escaped.push((Rc::downgrade(&frame), id));
            } else {
                Rc::make_mut(&mut self.world.cells).remove(&id);
            }
        }
        if self.escaped.len() >= self.sweep_at {
            self.sweep();
        }
        result
    }

    /// Let go of the cells nothing can ask for any more.
    pub(crate) fn sweep(&mut self) {
        let (kept, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut self.escaped).into_iter().partition(|(frame, _)| frame.strong_count() > 0);
        self.escaped = kept;
        self.sweep_at = SWEEP_LEAST.max(self.escaped.len() * 2);
        if !gone.is_empty() {
            let cells = Rc::make_mut(&mut self.world.cells);
            for (_, id) in gone {
                cells.remove(&id);
            }
        }
    }

    /// One argument of a host call that runs it itself. A packet in it is
    /// run too.
    fn part(&mut self, chunk: &ChunkRef, mut at: usize, env: &Env, mode: Mode) -> Outcome {
        // These have run it already
        let is_done = matches!(chunk.bytes[at], HOLE | AGAIN | ONCE);
        match self.exec(chunk, &mut at, env, mode)? {
            Value::Code(code) if !is_done => self.run_code(&code, None, mode),
            value => Ok(value),
        }
    }

    fn part_true(&mut self, chunk: &ChunkRef, at: usize, env: &Env) -> Result<bool, Signal> {
        let value = self.part(chunk, at, env, Mode::Evaluate)?;
        self.tested(&value)
    }

    /// The host calls that say when their arguments run, and how. Each has
    /// its length before it. They are how telling something reaches what it
    /// is made of.
    fn form(&mut self, call: HostCall, chunk: &ChunkRef, at: &mut usize, env: &Env, mode: Mode) -> Outcome {
        let count = chunk.count(at);
        let mut parts = [None; 3];
        for index in 0..count {
            let length = chunk.count(at);
            if let Some(part) = parts.get_mut(index) {
                *part = Some(*at);
            }
            *at += length;
        }
        let too_few = || fault(format!("@{} needs more than that", call.name()));
        let Some(first) = parts[0] else { return too_few() };
        let second = match (call, parts[1]) {
            (HostCall::If | HostCall::While | HostCall::And | HostCall::Or, None) => return too_few(),
            (_, second) => second.unwrap_or(first),
        };
        match (call, mode) {
            // How to ask it, how to make it so, and how to make it not so. A
            // deed is the same, but happens each time it is told
            (HostCall::Fact | HostCall::Deed, Mode::Evaluate) => self.part(chunk, first, env, mode),
            (HostCall::Fact | HostCall::Deed, _) => match parts[if mode == Mode::Assert { 1 } else { 2 }] {
                Some(how) => self.part(chunk, how, env, Mode::Assert),
                None => wrong(mode),
            },
            (HostCall::And, Mode::Evaluate) => {
                if self.part_true(chunk, first, env)? { self.part(chunk, second, env, mode) } else { Ok(Value::Bool(false)) }
            }
            (HostCall::And, Mode::Assert) => {
                self.part(chunk, first, env, mode)?;
                self.part(chunk, second, env, mode)
            }
            (HostCall::Or, Mode::Evaluate) => {
                if self.part_true(chunk, first, env)? { Ok(Value::Bool(true)) } else { self.part(chunk, second, env, mode) }
            }
            (HostCall::And | HostCall::Or, _) => wrong(mode),
            (HostCall::Not, Mode::Evaluate) => Ok(Value::Bool(!self.part_true(chunk, first, env)?)),
            (HostCall::Not, Mode::Assert) => self.part(chunk, first, env, Mode::Retract),
            (HostCall::Not, Mode::Retract) => self.part(chunk, first, env, Mode::Assert),
            (HostCall::If, _) => {
                let chosen = if self.part_true(chunk, first, env)? { Some(second) } else { parts[2] };
                chosen.map_or(Ok(Value::Nothing), |chosen| self.part(chunk, chosen, env, mode))
            }
            (HostCall::While, _) => {
                while self.part_true(chunk, first, env)? {
                    crate::stop::check();
                    self.part(chunk, second, env, Mode::Assert)?;
                }
                Ok(Value::Nothing)
            }
            // The rest of what a condition begins from is only for `begins`
            (HostCall::Run | HostCall::BeginFrom, _) => self.part(chunk, first, env, mode),
            (HostCall::Assert, _) => self.part(chunk, first, env, Mode::Assert),
            (HostCall::CatchStop, _) => match self.part(chunk, first, env, Mode::Assert) {
                Ok(_) => Ok(Value::Bool(true)),
                Err(Signal::Stop) => Ok(Value::Bool(false)),
                Err(signal) => Err(signal),
            },
            // Which place this is says whose `return` ends it
            (HostCall::CatchReturn, _) => {
                let Some(body) = parts[1] else { return too_few() };
                let Value::Place(exit) = self.part(chunk, first, env, Mode::Evaluate)? else { return fault("@catch-return needs a place to know it by") };
                self.exits.push(exit);
                let result = self.part(chunk, body, env, mode);
                self.exits.pop();
                match result {
                    Err(Signal::Return(from, value)) if from == exit => Ok(value),
                    result => result,
                }
            }
            _ => self.place_of(chunk, first, env).map(Value::Place),
        }
    }

    /// The list that whatever passes a test of `@item()` has to be in, if
    /// the test says so with `@begin-from`: the lowest rank, and of those the
    /// first written. It is found without testing anything, so while this
    /// looks, the item is something that no code could have made.
    pub(crate) fn beginning(&mut self, test: &Code) -> Outcome {
        const ANYTHING: Value = Value::Place(Place::Cell(u64::MAX));
        let outer = self.item.replace(ANYTHING);
        self.matching += 1;
        let env = if test.knowing.is_empty() { test.env.clone() } else { self.knowing(&test.knowing, test.env.clone()) };
        let found = self.begins(&test.chunk, test.at as usize, &env, &ANYTHING);
        self.matching -= 1;
        self.item = outer;
        Ok(found?.map_or(Value::Nothing, |(_, list)| list))
    }

    /// Where the part of a test at a place begins, and its rank. What can't
    /// be worked out without knowing what the item is doesn't say.
    fn begins(&mut self, chunk: &ChunkRef, at: usize, env: &Env, it: &Value) -> Result<Option<(i64, Value)>, Signal> {
        self.deeper()?;
        let depth = self.depth;
        let found = self.begins_at(chunk, at, env, it);
        self.depth = depth - 1;
        match found {
            Err(Signal::Fault(_)) => Ok(None),
            found => found,
        }
    }

    fn begins_at(&mut self, chunk: &ChunkRef, mut at: usize, env: &Env, it: &Value) -> Result<Option<(i64, Value)>, Signal> {
        let at = &mut at;
        match chunk.byte(at) {
            KNOWING => {
                let names = chunk.names(at);
                let env = self.knowing(&names, env.clone());
                self.begins(chunk, *at, &env, it)
            }
            DEFERRED => {
                chunk.names(at);
                self.begins(chunk, *at, env, it)
            }
            BLOCK if chunk.count(at) == 1 => self.begins(chunk, *at, env, it),
            ONCE => self.begins(chunk, *at, env, it),
            PACKET => {
                chunk.count(at);
                self.begins(chunk, *at, env, it)
            }
            AGAIN => match self.exec(chunk, at, env, Mode::Evaluate)? {
                Value::Code(code) => self.begins(&code.chunk, code.at as usize, &code.env, it),
                _ => Ok(None),
            },
            op @ (HOLE | HELD | PASSED) => {
                *at += (op != HOLE) as usize;
                match local(chunk.name(at), env)?.clone() {
                    Value::Code(code) => {
                        let env = if code.knowing.is_empty() { code.env.clone() } else { self.knowing(&code.knowing, code.env.clone()) };
                        self.begins(&code.chunk, code.at as usize, &env, it)
                    }
                    _ => Ok(None),
                }
            }
            CALL => {
                let index = chunk.count(at);
                let values = self.all(chunk, at, env)?;
                let def = self.world.defs[index].clone();
                match &def.body {
                    Body::Source { .. } => {
                        let code = self.code(index).or_else(fault)?;
                        self.begins(&code, 0, &framed(def.params.clone(), values, None), it)
                    }
                    Body::Packet(Value::Code(code)) => self.begins(&code.chunk, code.at as usize, &framed(def.params.clone(), values, code.env.clone()), it),
                    _ => Ok(None),
                }
            }
            op if op >= HOST => {
                let call = HostCall::ALL[(op - HOST) as usize];
                // The condition after `where` calls the item `it` as well
                if call == HostCall::WithIt {
                    let given = self.all(chunk, at, env)?;
                    let [about, Value::Code(code)] = &given[..] else { return Ok(None) };
                    if about != it {
                        return Ok(None);
                    }
                    let outer = (self.world.it.replace(it.clone()), self.item.take());
                    let env = if code.knowing.is_empty() { code.env.clone() } else { self.knowing(&code.knowing, code.env.clone()) };
                    let found = self.begins(&code.chunk, code.at as usize, &env, it);
                    (self.world.it, self.item) = outer;
                    return found;
                }
                if !matches!(call, HostCall::Run | HostCall::Fact | HostCall::Deed | HostCall::And | HostCall::BeginFrom) {
                    return Ok(None);
                }
                let mut parts = Vec::new();
                for _ in 0..chunk.count(at) {
                    let length = chunk.count(at);
                    parts.push(*at);
                    *at += length;
                }
                match (call, &parts[..]) {
                    (HostCall::And, [first, second, ..]) => {
                        let first = self.begins(chunk, *first, env, it)?;
                        let second = self.begins(chunk, *second, env, it)?;
                        Ok(match (first, second) {
                            (Some(first), Some(second)) => Some(if second.0 < first.0 { second } else { first }),
                            (first, second) => first.or(second),
                        })
                    }
                    (HostCall::BeginFrom, [_, subject, rank, list, ..]) => {
                        if self.part(chunk, *subject, env, Mode::Evaluate)? != *it {
                            return Ok(None);
                        }
                        let (rank, list) = (self.part(chunk, *rank, env, Mode::Evaluate)?, self.part(chunk, *list, env, Mode::Evaluate)?);
                        Ok(match (rank, list) {
                            (Value::Number(rank), list @ Value::List(_)) => Some((rank, list)),
                            _ => None,
                        })
                    }
                    (_, [first, ..]) => self.begins(chunk, *first, env, it),
                    _ => Ok(None),
                }
            }
            _ => Ok(None),
        }
    }

    /// The place some code names, so that it can be changed: gold, or the
    /// lamp's weight, or anything defined as one of those.
    fn place_of(&mut self, chunk: &ChunkRef, mut at: usize, env: &Env) -> Result<Place, Signal> {
        let at = &mut at;
        const ONLY_READ: &str = "this can be read, but not changed";
        match chunk.byte(at) {
            VARIABLE => Ok(Place::Variable(chunk.number(at) as u32)),
            KNOWING | DEFERRED => {
                chunk.names(at);
                self.place_of(chunk, *at, env)
            }
            BLOCK if chunk.count(at) == 1 => self.place_of(chunk, *at, env),
            ONCE => self.place_of(chunk, *at, env),
            PACKET => {
                chunk.number(at);
                self.place_of(chunk, *at, env)
            }
            AGAIN => match self.exec(chunk, at, env, Mode::Evaluate)? {
                Value::Place(place) => Ok(place),
                Value::Code(code) => self.place_of(&code.chunk, code.at as usize, &code.env),
                _ => fault(ONLY_READ),
            },
            op @ (HOLE | HELD | PASSED) => {
                *at += (op != HOLE) as usize;
                let name = chunk.name(at);
                match local(name, env)? {
                    Value::Cell(id) => Ok(Place::Cell(*id)),
                    Value::Place(place) => Ok(*place),
                    Value::Code(code) => {
                        let code = code.clone();
                        self.place_of(&code.chunk, code.at as usize, &code.env)
                    }
                    _ => fault(format!("\"{name}\" is a hole filled with a value, so it can't be changed")),
                }
            }
            CALL => {
                let index = chunk.count(at);
                let values = self.all(chunk, at, env)?;
                let def = self.world.defs[index].clone();
                match &def.body {
                    Body::Source { .. } => {
                        let code = self.code(index).or_else(fault)?;
                        self.place_of(&code, 0, &framed(def.params.clone(), values, None))
                    }
                    _ => fault(format!("\"{}\" can't be changed", def.head)),
                }
            }
            op if op >= HOST && chunk.count(at) == 1 => match HostCall::ALL[(op - HOST) as usize] {
                HostCall::Peek => match self.exec(chunk, at, env, Mode::Evaluate)? {
                    Value::Place(place) => Ok(place),
                    _ => fault("this can't be changed"),
                },
                _ => fault(ONLY_READ),
            },
            _ => fault(ONLY_READ),
        }
    }

    // Definitions

    pub(crate) fn call(&mut self, index: usize, values: Vec<Value>, mode: Mode) -> Outcome {
        if self.trace.is_none() {
            return self.call_def(index, values, mode);
        }
        let event = self.doing(|| Did::Call(index, values.clone()));
        let result = self.call_def(index, values, mode);
        self.done(event, &result);
        result
    }

    fn call_def(&mut self, index: usize, values: Vec<Value>, mode: Mode) -> Outcome {
        let def = self.world.defs[index].clone();
        self.deeper()?;
        let result = match &def.body {
            Body::Packet(Value::Code(code)) => self.run_code(code, Some((def.params.clone(), values)), mode),
            Body::Packet(_) if def.is_gone() => fault(format!("definition {index} was left out of this story, although something uses it")),
            Body::Packet(value) => Ok(value.clone()),
            Body::Versions(versions) => self.call_versions(index, versions, values, mode),
            Body::Source { group, .. } => match self.code(index) {
                Err(message) => fault(message),
                Ok(code) => {
                    let env = if values.is_empty() { None } else { framed(def.params.clone(), values, None) };
                    if &**group == "tail" {
                        self.exec(&code, &mut 0, &env, Mode::Evaluate).and_then(|value| self.run_in(value, mode))
                    } else {
                        self.exec(&code, &mut 0, &env, mode)
                    }
                }
            },
        };
        self.depth -= 1;
        result.map_err(|signal| match signal {
            // A story built for release doesn't say where anything is from
            Signal::Fault(message) if !def.head.is_empty() && message.lines().count() < 8 => {
                Signal::Fault(format!("{message}\n  in {} ({}:{})", def.head, def.file, def.line))
            }
            signal => signal,
        })
    }

    /// The versions of a routine, the closest first, and of those where
    /// neither is closer, the newest.
    fn in_order(&mut self, index: usize, versions: &[usize]) -> Rc<Vec<usize>> {
        if let Some(known) = self.ordered.get(&index) {
            return known.clone();
        }
        let mut left: Vec<(usize, Rc<Term>)> = versions.iter().map(|v| (*v, self.when_term(*v))).collect();
        let mut order = Vec::with_capacity(left.len());
        while !left.is_empty() {
            let closer = |a: &Term, b: &Term| logic::implies(&self.world, a, b) && !logic::implies(&self.world, b, a);
            let closest = (0..left.len()).find(|i| !(0..left.len()).any(|j| j != *i && closer(&left[j].1, &left[*i].1)));
            order.push(left.remove(closest.unwrap_or(0)).0);
        }
        let order = Rc::new(order);
        self.ordered.insert(index, order.clone());
        order
    }

    /// Run those versions of a routine that fit: the closest for an answer,
    /// or to make a fact so, and otherwise all of them, from the general to
    /// the particular. One that says `instead` takes the place of any less
    /// close.
    fn call_versions(&mut self, index: usize, versions: &[usize], values: Vec<Value>, mode: Mode) -> Outcome {
        let mut chosen: Vec<usize> = Vec::new();
        for version in self.in_order(index, versions).iter().copied() {
            let def = self.world.defs[version].clone();
            if let Some(when) = def.when {
                let fits = self.call(when, values.clone(), Mode::Evaluate)?;
                if !self.tested(&fits)? {
                    continue;
                }
            }
            chosen.push(version);
            // One like `(x) is heavy` is a fact, and is made so once
            if mode != Mode::Assert || def.instead || def.level == COMPARISON {
                break;
            }
        }
        if chosen.is_empty() && mode == Mode::Retract {
            return wrong(mode);
        }
        let mut last = Value::Nothing;
        for version in chosen.into_iter().rev() {
            last = self.call(version, values.clone(), mode)?;
        }
        Ok(last)
    }

    /// A definition's body as bytecode, matching it if it hasn't been.
    pub(crate) fn code(&mut self, index: usize) -> Result<ChunkRef, String> {
        if let Some(code) = &*self.world.defs[index].code.borrow() {
            return Ok(code.clone());
        }
        let code = assemble(&*self.compiled(index)?);
        *self.world.defs[index].code.borrow_mut() = Some(code.clone());
        Ok(code)
    }

    /// The same as a tree, for asking about.
    pub fn compiled(&mut self, index: usize) -> Result<Rc<Node>, String> {
        let def = self.world.defs[index].clone();
        if let Some(node) = &*def.compiled.borrow() {
            return Ok(node.clone());
        }
        let Body::Source { text, line, group } = &def.body else { return Err("a closure needs no matching".into()) };
        let library = self.world.library.clone();
        if let Some(node) = library.as_ref().and_then(|l| l.node(index)) {
            *def.compiled.borrow_mut() = Some(node.clone());
            return Ok(node);
        }
        let known = def.code.borrow().as_ref().map(|code| read(code, &mut 0, Some(&self.world)));
        let node = match known {
            Some(node) => node,
            None => {
                let breaks = (0..text.len()).filter(|p| text[*p] == '\n' as Sym).collect();
                let known = holes(&def.elems).copied().chain([exit()]).collect();
                let mut matcher = Matcher::new(text.clone(), known).from_line(*line, Rc::new(breaks));
                let start = matcher.skip_lines(self, 0);
                matcher.within(start, text.len());
                let made = |vm: &Vm| (vm.consulted, vm.world.variables.len(), vm.world.memories.len());
                let before = made(self);
                self.compiling.push(index);
                let read = self.whole(&mut matcher, start, group, 1, &def.file, *line);
                self.compiling.pop();
                if made(self) != before {
                    self.unkept.insert(index);
                }
                catching(self, &read?)
            }
        };
        debug_assert!(find_choice(&node).is_none());
        if let Some(library) = library {
            library.matched(index, &node);
        }
        *def.compiled.borrow_mut() = Some(node.clone());
        Ok(node)
    }
}

fn local(name: Name, env: &Env) -> Result<&Value, Signal> {
    look_up(env, &name).ok_or_else(|| Signal::Fault(format!("\"{name}\" has nothing in it here")))
}

fn packet(chunk: &ChunkRef, at: usize, env: &Env) -> Value {
    Value::Code(Rc::new(Code { chunk: chunk.clone(), at: at as u32, env: env.clone(), knowing: Vec::new() }))
}
