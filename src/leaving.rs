//! `return`, which ends the routine or rule that it is written in.
//!
//! It is often in code that something else runs, as in `for each x in L { if
//! x > 3, return x }`, where the braces are a closure that `for each` was
//! given. So it can't be that whatever is running ends. Instead, a body with
//! a `return` in it is read as though it were
//!
//! ```text
//! let (return) be nothing
//! @catch-return(where (return) is kept, { the body })
//! ```
//!
//! and `return x` is `@return(x, where (return) is kept)`. What `let` makes is
//! new each time that a block is run, and code in the block can use it
//! wherever it is run from, which is all that this needs. A body without a
//! `return` is left as it was.

use crate::host::HostCall;
use crate::vm::Vm;
use crate::world::*;
use std::rc::Rc;

/// What a body knows its own end by. Nobody can write a name with brackets.
pub fn exit() -> Name {
    "(return)".into()
}

/// Where a `return` goes.
pub fn to_exit() -> Rc<Node> {
    Rc::new(Node::Place(exit()))
}

fn is_exit(arg: &Arg) -> bool {
    matches!(arg, Arg::Run(node) if matches!(&**node, Node::Place(name) if *name == exit()))
}

/// Each `return` in some code, not counting those for something inside it
/// with an end of its own.
fn each_return<'a>(node: &'a Node, found: &mut dyn FnMut(usize, &'a [(Name, Arg)])) {
    match node {
        Node::Call { def, args } if args.iter().any(|(_, arg)| is_exit(arg)) => found(*def, args),
        Node::Call { args, .. } => args.iter().for_each(|(_, Arg::Run(arg) | Arg::Unrun(arg))| each_return(arg, found)),
        Node::Host { name: HostCall::CatchReturn, .. } => {}
        Node::Host { args: nodes, .. } | Node::Block(nodes) | Node::List(nodes) => nodes.iter().for_each(|node| each_return(node, found)),
        Node::Line(_, inner) | Node::Let(_, inner) | Node::Named(_, inner) | Node::Deferred(_, inner) | Node::Packed(inner) | Node::Again(inner) | Node::Later(inner)
            | Node::Once(inner) => each_return(inner, found),
        Node::Choice { options, .. } => options.iter().for_each(|node| each_return(node, found)),
        _ => {}
    }
}

/// What each `return` in some code gives, or nothing where that can't be
/// seen from here.
pub fn returned<'a>(vm: &mut Vm, node: &'a Node) -> Vec<Option<&'a Rc<Node>>> {
    let mut found = Vec::new();
    each_return(node, &mut |def, args| found.push((def, args)));
    let given = |vm: &mut Vm, def: usize, args: &'a [(Name, Arg)]| {
        let meaning = vm.meaning(def)?;
        let Node::Host { name: HostCall::Return, args: returned } = &*meaning else { return None };
        let Node::Local(hole) = &**returned.first()? else { return None };
        args.iter().find_map(|(name, arg)| if name == hole { Some(match arg { Arg::Run(node) | Arg::Unrun(node) => node }) } else { None })
    };
    found.into_iter().map(|(def, args)| given(vm, def, args)).collect()
}

/// A body that ends at any `return` in it. In braces, it is what is in them
/// that does, as that is what will be run.
pub fn catching(vm: &mut Vm, body: &Rc<Node>) -> Rc<Node> {
    let mut any = false;
    each_return(body, &mut |_, _| any = true);
    if !any {
        return body.clone();
    }
    match &**body {
        Node::Call { def, args } if args.len() == 1 && vm.is_braces(*def) => {
            let (name, Arg::Run(inner) | Arg::Unrun(inner)) = &args[0];
            Rc::new(Node::Call { def: *def, args: vec![(*name, Arg::Unrun(catching(vm, inner)))] })
        }
        Node::Packed(inner) => Rc::new(Node::Packed(catching(vm, inner))),
        _ => Rc::new(Node::Block(vec![
            Rc::new(Node::Let(exit(), Rc::new(Node::Literal(Value::Nothing)))),
            Rc::new(Node::Host { name: HostCall::CatchReturn, args: vec![to_exit(), body.clone()] }),
        ])),
    }
}
