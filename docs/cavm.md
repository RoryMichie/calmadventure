# The CalmAdventure Virtual Machine

Specification, format 28.

1. Overview
2. Statistics
3. Costs and benefits
4. Values
5. Machine state
6. Reading the examples
7. Execution
8. Parsing
9. Turns, undo and saving
10. Packing
11. Core opcodes
12. Host calls

Appendices: A, encoding; B, story file format.

The implementation in `src/` is authoritative. `tests/spec.rs` checks the names and flags of the opcodes against it.

## 1. Overview

The CAVM runs interactive fiction. It holds a world, reads text using a grammar that is part of that world, and runs the code that the text turns out to mean. The same machine compiles a story and plays it.

### 1.1 The world

What a story remembers from one turn to the next is in one value, the `World` (section 5): objects, variables, relations, the grammar, the code, the history of what has been done, and the state of the random number generator.

* A story file is the world as the compiler left it.
* A save is the world at some later time.
* Undo goes back to an earlier world. Keeping one is cheap, since two worlds share whatever is the same in both.

Memory has no numbered addresses. Code reaches the world through typed values, such as an object or a pointer to one of its properties.

### 1.2 Code that can be asked questions

Code is a tree of expressions. Running it is only one of the things that the machine can do with it. Given `the door is shut`, it can ask:

| Question | Name | Asked by |
| --- | --- | --- |
| Is it true, or what is its value? | evaluate | any operand, such as the test of an `if` |
| Can you make it true, or do it? | assert | any statement |
| Can you make it false? | retract | `not`, in a statement |
| Where is it kept? | locate | `address-of` |
| What does it require? | inspect | `run-rules`, `find-triggers` and `find-past-triggers`, and the choice between versions of a routine |
| Where are the objects it could be true of? | search | `beginning` |

The first three run the code, and are called modes (7.1). The last two look into it without running all of it. Inspecting it is how one condition is found to imply another (7.8), so that the rule with the more particular condition goes first.

While a condition is evaluated, the machine can also note everything that it reads. This is how a watch knows when to evaluate it again (7.7).

So a story defines a condition once, and it works everywhere:

```cas
closed is a property
The door is an item
The gate is an item
def (x) is shut = @fact(x's closed, x's closed is true, x's closed is false)

the door is shut // Asserted
say @run(the door is shut) // Evaluated
the door is not shut // Retracted

// Evaluated again when something it read has changed
@watch({the door is shut}, {say "Bang!"})
@begin-watching()
the door is shut
the gate is shut

// Inspected: the second test implies the first, so its rule goes first
def door rule = @list({the door is shut}, {say "The door is shut."}, false)
def siege rule = @list({the door is shut and the gate is shut}, {say "Nobody can get in."}, false)
@run-rules(@list(door rule, siege rule), false)
```
```says
true
Bang!
Nobody can get in.
The door is shut.
```

Nothing was written about watching or about rules when `is shut` was defined. The machine works out the answers from the opcodes in its definition, and each entry in section 12 says how that opcode answers.

### 1.3 The parser

The machine reads source and the player's commands with one parser (section 8). Its grammar is a set of productions in the world. A story adds to them, so it can extend the language that it is written in, and it can do so during play.

In play, everything that happens begins with a stream of tokens:

1. Build the stream, for example from a line of input.
2. Parse it, with `root` as the start symbol. The result is an expression.
3. Assert that expression.

What the player types can only reach the productions that `root` leads to for a command. Those for source are out of reach, unless the story makes a way to them.

In this story, the first production is for source, and the second is for the player:

```cas
use ministdlib.cai
def greet (who) = say "Hello, [who]."
when typing "greet [name: word]", greet name
```
```play
>greet Viv
Hello, Viv.
```

### Terms

| Here | In the language and its docs |
| --- | --- |
| class | class; an object used as another's prototype |
| parameter | hole |
| call | deploy; a call is a deployment |
| result | return value |
| production, nonterminal | pattern, group |
| environment | none; what lexical scope refers to |

## 2. Statistics

### Instruction set

| | |
| --- | --- |
| Core opcodes | 23 |
| Host calls | 141 |
| Mean instruction length | 2.2 bytes, immediates included |
| Deepest expression in the sample stories | 17 |

### Limits

| | |
| --- | --- |
| Integers | signed 64-bit; overflow faults |
| Object IDs | 32-bit |
| Property IDs | 30-bit |
| Call depth | 4,000 |
| `range` | 1,000,000 elements |
| Undo | 200 turns, held by the host |
| Native stack | 1 GB reserved |
| Text, lists, code | bounded by memory |

### Story sizes

Built with `--release`.

| Story | Source lines | File | Uncompressed | Bytecode | Instructions |
| --- | --- | --- | --- | --- | --- |
| `guess.cas`, with `ministdlib.cai` | 28 | 3.6 KB | 18.2 KB | 2.9 KB | 1,373 |
| `bedroom.cas` | 13 | 7.7 KB | 38.4 KB | 12.6 KB | 5,816 |
| `house.cas` | 70 | 8.4 KB | 40.8 KB | 13.7 KB | 6,315 |
| `blackjack.cas` | 98 | 9.5 KB | 43.2 KB | 14.1 KB | 6,538 |
| Generated, 100 rooms, 577 objects | 1,504 | 12 KB | | | |

The standard library accounts for about 7 KB, and the small one for about 2.5 KB. The generated story is repetitive, so it compresses unusually well. A save contains the whole state, code included: 10 KB for `house.cas`.

### Instruction frequency

Static counts in `house.cas`. Core opcodes are 61% of the total, and 92 of them all occur.

| Opcode | Share |
| --- | --- |
| `variable` | 8.4% |
| `value` | 8.0% |
| `object` | 7.1% |
| `hole` | 6.8% |
| `call` | 6.5% |
| `later` | 4.7% |
| `once` | 4.7% |
| `fact` | 4.4% |
| `closure` | 4.0% |
| `property-address` | 3.2% |

### Speed

One Windows desktop, December 2026.

| Operation | Time |
| --- | --- |
| One instruction, on average | about 20 ns |
| Loop iteration: compare, increment a variable | 225 ns |
| The same through a call | 300 ns |
| The same with a list append | 337 ns |
| One call of recursive `fib` | 253 ns |

| Operation | 1 room, 49 objects | 100 rooms, 577 objects |
| --- | --- | --- |
| Load a story file | 0.53 ms | 1.31 ms |
| `look` | 0.051 ms | 0.053 ms |
| `take lamp0` | 0.053 ms | 0.243 ms |
| `north` | 0.035 ms | 0.077 ms |
| Input that fails to parse | 0.026 ms | 0.034 ms |
| Undo snapshot | 0.001 ms | 0.002 ms |
| Compile | 5 ms | 190 ms |

A path from corner to corner of a grid of 20 by 20 rooms, by all 12 directions, takes about 1.5 ms.

`take` scales with the number of rules on that action, since every condition is evaluated. The generated story has some for each room.

To reproduce:

```
cargo run --release --example census -- games/house.cas
cargo run --release --example bench -- 1 100
```

The compiler passes over patterns that couldn't match where it is (`heads.rs`). To check that a change like that alters nothing else, `differ` breaks stories in many small ways, and compares what two builds of `ca` say of them:

```
cargo run --release --example differ -- old/ca.exe new/ca.exe games/bedroom.cas games/house.cas
```

What is said of a line that can't be read is worked out by trying guesses (`hints.rs`): a word that could have been misspelt, and then each word that could have come next. `hints` leaves out or misspells words of stories, and counts how often each of two builds says the right one:

```
cargo run --release --example hints -- old/ca.exe new/ca.exe games/house.cas games/blackjack.cas
```

The standard library isn't compiled with each story. `build.rs` does it once, when `ca` is built, and puts an image of the result in the program (`library.rs`): the world as it is after `use stdlib.cai` or `use ministdlib.cai`, and what each definition's body comes to. Without the image, one room takes 85 ms.

* The image is only used if the `use` is the first thing in the story, and any of the library's files that are beside it are the same as the usual ones. Otherwise the source is read.
* `ca image mylib.cai` writes the image of another library to `mylib.image`, which is used in the same way. It has a hash of the build of `ca` that made it, and of each file that was read or looked for. If any is different, it is made again when it is next wanted. If none is, `ca image` leaves it as it is, and it makes none for a copy of the standard library that hasn't been changed.
* A story can change what the library's own code means, by adding a pattern or a name that could be read there. Each pattern, name, verb and scope that is added is looked for in the text of the library's bodies, and a body that could have it is matched again from source. What a definition gives is part of how those that use it are read, so the same is done for all that use it, however far off. When a definition is replaced, or a property becomes an adjective, it is also done for all that could use any of those. If a body then comes to something else, or a definition was replaced, all of the library is checked again for what is told and can only be asked.
* Anything new that matching can depend on has to be reported in the same way, by one of the `adding_` functions in `library.rs`, or those beside them. Forgetting that gives no error, only a story that does the wrong thing.

`collide` is there to find that. It makes stories whose definitions use the library's own words, compiles each with the image and without, and compares everything they come to. Run it after any change to the matcher, or to what can be declared. The second number is a seed:

```
cargo run --release --example collide -- 2000 1
```

`cargo run --release --example image -- games/house.cas` gives the size of each image, and how long a story takes with and without it.

## 3. Costs and benefits

**Costs**

* Dispatch is a recursive call per instruction, and parameters are looked up by name, so computation is slow.
* State has no program counter or call stack in it, so saving is only possible between turns, and not while `input` waits.
* The file format mirrors the Rust types, and parts of the behaviour are defined only by the implementation.

**Benefits**

* Undo, save, restart and story files share one mechanism.
* Bytecode decompiles directly to an expression tree (`ca list`).
* Mode errors are found at compile time.
* A fault aborts one turn and can't corrupt memory.

## 4. Values

### 4.1 Types

```
nothing             the null value
bool
number              i64
text                immutable Unicode string
template            list of parts, concatenated when rendered; optional `it` object
closure             code + environment
object              object ID
property            property ID
variable            global variable ID (a reference, not the contents)
pointer             reference to a variable, an object's property, or a cell
list                sequence of values
stream              sequence of tokens
```

Lists and texts have value semantics. Assignment never aliases. Lists are copied on write, and only if shared.

A **cell** holds the current value of a `let` variable. Cells are internal, and `type` never returns one.

### 4.2 Truth

False: nothing, `false`, `0`, the empty text, the empty list. Everything else is true, including a template that would render as empty.

An object is neither. Testing one faults, wherever the result of a condition is needed: in `if`, `while`, `and`, `or`, `not`, `filter`, `find`, a guard, a rule or a watch. `or` returns its second value untested, so an object there faults only if something then tests it.

### 4.3 Equality

* Text or template against text or template: compared after rendering.
* Anything else: same type and same contents. Elements of a list are compared structurally, without rendering.
* Closures: same code and same environment.

### 4.4 Rendering

Conversion to text.

```
nothing             ""
bool                "true" or "false"
number              decimal
text                itself
object, property    its name
variable, pointer   the value referred to, rendered
closure             the result of calling it, rendered
list                "a, b, and c"
template            each part rendered, then concatenated
```

A template with an `it` object is rendered with `it` set to that object. `print` and `print-line` also capitalise any non-literal part of a template that starts a sentence.

## 5. Machine state

The whole state is one value of type `World`. A story file, a save file and an undo snapshot are each a `World`.

```
struct World {
  metas: [Meta]                   // what each negative token stands for
  defs: [Def]                     // productions and routines
  groups: {name: [def]}           // nonterminal -> its productions
  scopes: {name: def}             // named sets of objects, for parsing
  levels: {name: i16}             // precedence levels added by the story
  names: {text: object | variable | property}
  objects: [Object]
  variables: [value]
  cells: {u64: value}
  properties: [text]              // property names
  adjectives: {property}          // those that are only true or false
  relations: [Relation]           // see 5.2
  links: {(object, property, object): value}  // values carried by links, see 5.2
  owners: {property: [object]}    // classes a property is restricted to
  plurals: {text: object}         // second names for classes, used if `names` has none
  nouns: {text: text}             // plurals that nouns were given, for text
  aliases: {text: [text]}         // second names for objects, and the names of those, used if neither has one
  name: property?                 // the property called name, see 5.1
  article: property?              // the property called article, see 5.1
  it: value?                      // the implicit subject, see 5.4
  mentioned: [object]             // for resolving pronouns, latest last, at most 64
  random: u64                     // random number generator state
  seen: {u64}                     // hashes of source files already loaded
  story: u64                      // hash of all source; identifies the story
  fixed_dice: bool                // use a fixed random seed
  music: (text, i64)?             // file and volume, see 12.22
  verbs: {text: object}           // action names
  turn: i64
  deeds: [Deed]                   // action history
  memories: [Memory]              // conditions whose history is recorded
  remembered: {(memory, object): turn}
  watches: [Watch]                // see 7.7
  watching: bool                  // whether watches are active
}

struct Object {
  name: text
  renamed: bool                   // given a name since it was created
  aliases: [text]
  parent: object?                 // its class
  props: {property: value}
}
```

### 5.1 Property lookup

Reading property `p` of object `o`:

1. Search `o`, then its class, then that class's class, and so on. If `p` isn't found, the result is nothing.
2. If the value is a closure, call it with `it` = `o`, in the current mode, and return the result.
3. If the value is a template with no `it` object, return it with `it` = `o`.

Writing always sets the property on `o` itself. If `owners` has an entry for `p`, writing a value other than nothing or false faults unless `o` is an instance of one of the classes in it, or is one of them.

Two properties are special, once they are declared:

* `name` reads and writes the `name` of the object, not `props`. The value written is rendered first, and faults if it is empty. Writing it sets `renamed`.
* `article`, if it is found on a class and is empty text, is nothing unless `renamed` is set.

### 5.2 Relations

```
struct Relation {
  ends: [property; 2]             // the same one twice if undirected
  many: [bool; 2]                 // whether each holds a list, or one object
  loops: bool                     // whether following ends[0] can lead back to its start
}
```

The machine keeps the two ends consistent: `b` is in `a.ends[0]` exactly when `a` is in `b.ends[1]`.

* An end with `many` false holds an object or nothing. One with `many` true holds a list of objects without duplicates. Writing anything else faults.
* Writing an end removes the links that aren't in the new value and adds those that are missing, updating the other end of each. If the other end of a new link has `many` false, its previous link is removed first.
* A new link is inserted at the front of a list during play, or in order of object ID before play. When several are added at once, they are added from last to first.
* If `loops` is false, a write that would create a cycle faults, and changes nothing.
* The object at each end must satisfy `owners` for its property.
* Watches are notified once for each property that changed, after all of them have.
* Neither end is inherited.

The standard library declares `location` and `contents` this way.

A link can carry a value. `links` holds it under the object, `ends[0]` and the object that holds. An undirected link is stored both ways round, with the same value. Removing a link removes its value. Setting the value of a link that doesn't exist faults. Watches treat all values carried by links from one object as one location.

### 5.3 Objects as property keys

A property key of `2^30 + n` denotes object `n`. Such a key can be `ends[0]` of a relation. The library makes each direction object a relation between rooms.

### 5.4 `it`

A dynamically scoped register. These set it for the duration of a call and then restore it: property lookup, template rendering, `with-it`, `find`, `watch-each`, and `map` and `filter` when no parameter name is given.

The **item** is a second register, for what a description is being tested of. `with-item`, `filter-items` and `find-item` set it for the duration of a call and leave `it` alone. Whatever sets `it` in this way clears the item until it is done, and while the item is clear, reading it gives `it`. So in `rooms where there is a lamp in it`, the item is each lamp in turn and `it` is still the room. The item isn't part of the state.

### 5.5 Random numbers

splitmix64:

```
random += 0x9e3779b97f4a7c15
z = random
z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9
z = (z ^ (z >> 27)) * 0x94d049bb133111eb
z = z ^ (z >> 31)
result = low + ((z as u128 * (high - low + 1)) >> 64)
```

Additions and multiplications wrap at 64 bits, except the last line.

## 6. Reading the examples

All the examples are tested. A story is followed by one of these:

* what it prints when it is compiled, since top-level statements are executed then
* the error it stops with
* what happens when it is played, with each typed line after a `>`
* the bytecode of its definitions after packing, as `ca list` prints it, but without the definitions' numbers

Those on bytecode have their code in `#play-start`, which the machine executes first. The packer discards anything it can't reach from there.

Unless a story says which files it uses, it begins with these lines:

```
use kernel.cai
use objects.cai
item is a class
```

## 7. Execution

### 7.1 Modes

Every expression is executed in one of three modes.

* **evaluate**: compute its value.
* **assert**: make it true, or perform it.
* **retract**: make it false.

A statement is asserted. An operand is evaluated. For example, given `x is y` defined as `fact(equal(x, y), poke(address-of(x), y))`:

* in `if x is 5`, it is evaluated: compares
* as a statement, `x is 5` is asserted: assigns
* `not x is 5` as a statement retracts it: faults, because that `fact` has no third operand

Unless an entry says otherwise, a host call does the same when evaluated and asserted, and faults when retracted.
### 7.2 Environments

An environment is a chain of immutable frames, each mapping names to values. Calling a definition creates a frame with its parameters. `let` creates a frame with one name, bound to a cell. Lookup goes from the innermost frame outwards. Scope is lexical.

### 7.3 Forcing

Parameters and variables may hold closures as unevaluated code. Using one calls it. This operation is written `force`:

```
force(v, mode):
  if v is a closure: execute its code in its environment, in this mode
  if v is a cell:    force(the cell's contents, mode)
  otherwise:         v; faults if mode is retract
```

### 7.4 Strict and lazy host calls

A **strict** host call evaluates all its operands from left to right, then operates on the values.

A **lazy** one, marked `[lazy]`, decides which operands to execute, in which mode. It executes an operand with `run`:

```
run(x, mode):
  v = execute x in this mode
  if v is a closure, and x is not a `hole`, `again` or `once`: force(v, mode)
  otherwise: v
```

The exception prevents forcing twice, because those three have forced already or must not be.

### 7.5 Definitions

`call` runs a definition's body, which is one of:

* **Code.** Executed in a frame of the parameters, in the caller's mode.
* **A value.** Returned, or forced if it is a closure.
* **Versions**, for a routine defined several times with different `when` guards. Versions are sorted from most to least specific: A precedes B if A's guard implies B's (7.8), and otherwise the later definition is first. In evaluate or retract mode, or for a routine at the `comparison` level, only the first whose guard is true runs. In assert mode all whose guards are true run, from least to most specific, except that a version marked `instead` suppresses all less specific ones.

### 7.6 Non-local exits

* **Stop**: raised by `stop`. Caught by `catch-stop`, or ends the turn silently.
* **Return**: raised by `return`, with a value and the exit it is for. Caught by the `catch-return` that has the same exit, which gives the value. See 12.20.
* **Request**: raised by `undo`, `restart`, `quit`, `save` and `restore`, and by `input` at the end of input. Ends the turn and is handled by the host.
* **Fault**: a run-time error. Ends the turn, and the host prints the message. Changes already made are kept.

### 7.7 Watches

A watch is a condition and a handler. The handler runs whenever the condition changes from false to true.

1. While the condition is evaluated, the machine records each variable, property, class and name it reads.
2. A write to any of those causes the condition to be evaluated again.
3. All affected conditions are evaluated first. Then the handlers of those that became true run, synchronously, before the write returns.

Nothing prevents handlers from triggering each other indefinitely. The dependency sets aren't saved. They are rebuilt after undo or restore, before the next write.

A **memory** uses the same mechanism to record when a condition stops being true: the current turn is stored in `remembered`.

### 7.8 Implication

Used to order rules and routine versions by specificity. Both conditions are inlined, down to host calls, variables and constants. Calls to routines with several versions are left as calls. Then A implies B if any of these holds:

* A and B are identical and contain nothing unresolved
* A is a constant false, or B a constant true
* A is `or`: every branch implies B
* B is `and`: A implies every branch
* A is `and`: some branch implies B
* B is `or`: A implies some branch
* A is `not P` and B is `not Q`: Q implies P
* A is `is-instance(x, C)` or `equal(x, C)`, B is `is-instance(x, D)`, and C is D or a subclass of it
* both are `search-history` with the same first two operands, and A's test implies B's

Otherwise the machine assumes it doesn't. There is no arithmetic reasoning: `x > 5` isn't known to imply `x > 3`. Inlining stops at a depth of 60.

## 8. Parsing

### 8.1 Tokens

A token is an `i32`. Zero and up are Unicode code points. A negative token `-(n + 1)` refers to `metas[n]`, which is a named metacharacter such as `#command-start`, or a value embedded in the stream. Typed input yields only code points.

### 8.2 Productions

```
enum Elem {
  Literal(tokens)            // case-insensitive
  Either([tokens])           // alternatives
  Meta(token)
  Space                      // optional where no two words would join
  Hole { name, kind }        // parameter; kind is a nonterminal or a built-in class
}
```

`design.md` lists the built-in kinds. A production may have a guard, evaluated on its parameters. If the guard is false, the production doesn't match.

### 8.3 Algorithm

Recursive descent, memoised by position, nonterminal and parameters in scope. All possible end positions are kept, so parsing isn't greedy. Left-recursive productions are handled by growing from the results already found, subject to precedence.

For each end position and precedence level, the best parse is kept, compared by:

1. most literal characters matched
2. then fewest objects matched in scopes
3. then most names matched in full, counting each word matched by a hole of the kind `relating` or `unrelating` as one
4. then most guards passed
5. then fewest productions used

The spaces between the words of an object in a scope don't count as literal characters.

An exact tie keeps both parses, as an ambiguity. When a stream is executed, an ambiguity between productions, none of them in `phrase`, goes to the parse that uses the production with the highest number. If several use it, those stay ambiguous.

### 8.4 Side effects

Guards and scopes are evaluated during parsing. Host calls marked `[writes]` fault then, unless they write to a cell. The same applies while a watch condition or the status line is evaluated.

### 8.5 Failure

If a stream doesn't parse, or is ambiguous, the machine executes the stream `#misunderstood`, *report*. The report is a list:

```
1  reason: "which", "ambiguous", "empty", "verb", "missing", "all", "scope" or "sentence"
2  the scope that matched nothing, or ""
3  the remaining text at the point of failure
4  the candidate objects, if ambiguous
5  start index of the failing tokens
6  end index
7  the stream
8  the whole line as text
```

### 8.6 Streams executed by the machine

```
#play-start                          at the start of play
#command-start text #command-end     for each line of input
#misunderstood report                on a parse failure
#status                              to obtain the status line; writes fault
```

## 9. Turns, undo and saving

These are functions of the host.

* **Turn**: the host clones the `World`, then executes the line. If `begin-turn` was called and the line didn't end in a request, the clone is pushed on the undo stack. This includes turns that faulted.
* **Undo**: pops the undo stack.
* **Restart**: reloads the initial `World`, with a new seed derived from the old, and clears the undo stack.
* **Save**: writes the current `World`.
* **Restore**: loads a `World` with the same `story` hash. The previous state is pushed on the undo stack.

Cloning copies only references. Objects and tables are copied when first written to.

`random` is set to the host's seed when play starts, or to 1 if `fixed_dice` is set.

## 10. Packing

A story file is the world that the compiler left, after the packer has made it smaller and quicker:

* Small definitions are inlined. Only this produces `again`, `once` and `later`.
* Unreachable definitions are emptied, but keep their index.
* Source text is removed.
* `--release` also removes headings, file names and line numbers, and clears `fixed_dice`.
* `--debug` does none of this but remove the source text.

If a story can compile source at run time, nothing is removed as unreachable. That is so if it uses `tokenize`, `define`, `use` or `execute-source`, or has a parameter that accepts any expression in a command.

## 11. Core opcodes

These hold code together: constants, variables, parameters, calls and blocks. The compiler makes them, and source has no names for them.

Each entry gives the opcode's name, its immediates, and its operands in brackets. `mode` is the mode the instruction is executed in. Names are as `ca list` prints them. In the examples (section 6), the number on each line is the instruction's offset in its chunk, and operands are indented. A name after `@` is a host call.

This is how they answer the questions in 1.2. Each entry describes evaluating it, and asserting it is the same unless the entry mentions `mode`.

| Opcode | retract | locate | inspect | search |
| --- | --- | --- | --- | --- |
| constants, `object` | fault | fault | a known value | nothing |
| `list` | fault | fault | a list of what its items are | nothing |
| `variable` | retracts a closure in it, or faults | the variable | the variable | nothing |
| `hole`, `held`, `passed` | `hole` does as `variable` does | what it holds is located | what it holds | searches a closure in it |
| `call` | retracts the body | locates the body, or faults if `define` made it or there are several versions | the body, or only the call if there are several versions | searches the body, or nothing if there are several versions |
| `block` of one statement | as for the statement | as for the statement | as for the statement | as for the statement |
| any other `block` | fault | fault | implied only by the same block, or by nothing if it has a `let` | nothing |
| `using`, `again`, `once` | as for the operand | as for the operand | as for the operand | as for the operand |

### nothing, false, true

```
nothing -> (nothing)
false -> (bool)
true -> (bool)
```

Return the constant.

```cas
x is a variable
def in root: #play-start {
  @poke(@address-of(x), nothing)
  @poke(@address-of(x), false)
  @poke(@address-of(x), true)
}
```
```code
#play-start
    0  block of 3
    2    @poke
    4      @address-of
    7        variable 0: x
    9      nothing
   10    @poke
   12      @address-of
   15        variable 0: x
   17      false
   18    @poke
   20      @address-of
   23        variable 0: x
   25      true
```

### number

```
number  n:signed-varint -> (number)
```

Returns the constant n.

```cas
def in root: #play-start = say 3
```
```code
#play-start
    0  @print-line
    2    number 3
```

### value

```
value  v:value -> (any)
```

Returns a constant from the chunk's value table.

```cas
def in root: #play-start = say "Hello."
```
```code
#play-start
    0  @print-line
    2    value template ["Hello."]
```

### object

```
object  id:varint -> (object)
```

Returns a reference to an object.

```cas
The lamp is an item
def in root: #play-start = say the lamp
```
```code
#play-start
    0  @print-line
    2    object 1: lamp
```

### variable

```
variable  id:varint -> (any)
```

Loads a global variable and forces it: `force(variables[id], mode)`.

```cas
gold is 5
def in root: #play-start = @print-line(gold + 1)
```
```code
#play-start
    0  @print-line
    2    @add
    4      later
    5        variable 0: gold
    7      number 1
```

### hole

```
hole  name -> (any)
```

Loads a parameter or a `let` variable and forces it: `force(lookup(name), mode)`. Faults if the name is unbound.

```cas
def twice (code) {
  code
  code
}
def in root: #play-start = twice {say "Hi."}
```
```code
twice (code)
    0  block of 2
    2    hole code
    4    hole code
#play-start
    0  call twice (code)
    4    closure, 4 bytes
    6      @print-line
    8        value template ["Hi."]
```

### held

```
held  name -> (any)
```

Loads a parameter without forcing it, so a closure is returned as a closure. If the name is a `let` variable, returns a new closure that reads it, since cells are never exposed. Faults if the name is unbound.

The name is stored as a whole `hole` instruction, which is that closure's code.

```cas
plan is a variable
def later (code) = @poke(@address-of(plan), code)
def in root: #play-start = later {say "Now."}
```
```code
later (code)
    0  @poke
    2    @address-of
    5      variable 0: plan
    7    held code
#play-start
    0  call later (code)
    4    closure, 4 bytes
    6      @print-line
    8        value template ["Now."]
```

### passed

```
passed  name -> (any)
```

As `held`, except that an unbound name isn't a fault: it returns a closure over the current environment that looks the name up when called. Used to pass a parameter on as an argument.

```cas
def in root: #play-start {
  let n be 2
  say "[n] left"
}
```
```code
#play-start
    0  block of 2
    2    let n
    4      number 2
    6    @print-line
    8      @template
   10        list of 2
   12          passed n
   15          value " left"
```

### place

```
place  name -> (pointer)
```

Returns a pointer to a `let` variable's cell. Faults if the name is an ordinary parameter, since those are immutable. Compiled for a parameter of kind `variable`:

```cas
def clear (name: variable) = @poke(@variable-address(name), 0)
def in root: #play-start {
  let n be 2
  clear n
}
```
```code
#play-start
    0  block of 2
    2    let n
    4      number 2
    6    @poke
    8      @variable-address
   10        later
   11          place n
   13      number 0
```

### closure

```
closure  length:varint [body] -> (closure)
```

Creates a closure over the current environment. The body isn't executed. `length` is its size in bytes.

```cas
x is 0
def in root: #play-start = @watch({x > 5}, {say "Over five."})
```
```code
#play-start
    0  @watch
    2    closure, 7 bytes
    4      @less
    6        number 5
    8        later
    9          variable 0: x
   11    closure, 4 bytes
   13      @print-line
   15        value template ["Over five."]
```

### block

```
block  count:varint [statement*] -> (any)
```

Executes statements in order. All but the last are asserted. The last is executed in `mode`, and its value is returned. In retract mode, faults unless count is 1.

```cas
def in root: #play-start {
  say 1
  say 2
}
```
```code
#play-start
    0  block of 2
    2    @print-line
    4      number 1
    6    @print-line
    8      number 2
```

### block (with let)

```
block  count:varint [statement*] -> (any)
```

The same, where at least one statement is a `let`. Each `let` extends the environment of the statements after it. `ca list` prints this as `block` too, as in the next example.

### let

```
let  name [initial] -> (nothing)
```

Evaluates the operand, stores the value in a new cell, and binds the name to it for the rest of the block. When the block exits, the cell is freed, unless a closure or template that has escaped still refers to it. Valid only directly inside a `block` with `let`.

```cas
def in root: #play-start {
  let n be 4
  n += 1
}
```
```code
#play-start
    0  block of 2
    2    let n
    4      number 4
    6    @poke
    8      @address-of
   11        hole n
   13      @add
   15        hole n
   17        number 1
```

### list

```
list  count:varint [item*] -> (list)
```

Evaluates the operands in order and returns them as a list. Compiled for the repeated part of a pattern, such as the parts of a text. A list written in square brackets uses the host call.

```cas
gold is 5
def in root: #play-start = say "[gold] coins"
```
```code
#play-start
    0  @print-line
    2    @template
    4      list of 2
    6        closure, 2 bytes
    8          variable 0: gold
   10        value " coins"
```

### using

```
using  count:varint name* [body] -> (any)
```

Executes the body with the given names bound to the values last stored for them by `bind-name`. This is how a name introduced in a condition, as in `someone (called thief)`, is visible in the code that follows it.

```cas
def at comparison: it is called (name: naming) = @bind-name(name)
def in root: #play-start = @with-it(4, {if it is called n, say n})
```
```code
#play-start
    0  @with-it
    2    number 4
    4    closure, 18 bytes
    6      @if
    9        again
   10          @bind-name
   12            value "n"
   15        once
   16          using n
   19            @print-line
   21              later
   22                hole n
```

### deferred

```
deferred  count:varint name* [body] -> (any)
```

Executes the body. If the result is a closure, returns a copy of it that will bind the names as `using` does, at the time it is called. The packer turns this into `using` where it can see the closure, so it only remains where the closure is chosen during play. The operand itself is evaluated before the names are bound, so only a closure in it can use them.

```cas
which is 1
def at comparison: it is called (name: naming) = @bind-name(name)
def at statement: if (test: question) print (what: phrase using test) = @if(test, @print-line(what))
@with-it(4, {if it is called n print @nth(@list({n + 1}, {"Something."}), which)})
def in root: #play-start = @with-it(4, {if it is called n print @nth(@list({n + 1}, {"Something."}), which)})
```
```says
5
```
```code
if (test: question) print (what: phrase using test)
    0  @if
    3    hole test
    6    @print-line
    8      hole what
#play-start
    0  @with-it
    2    number 4
    4    closure, 30 bytes
    6      call if (test: question) print (what: phrase using test)
   10        @bind-name
   12          value "n"
   14        deferred, using n
   17          @nth
   19            @list
   21              closure, 7 bytes
   23                @add
   25                  later
   26                    hole n
   28                  number 1
   30              closure, 2 bytes
   32                value template ["Something."]
   34            variable 0: which
```

### call

```
call  def:varint argc:varint [argument*] -> (any)
```

Evaluates the arguments in order, then calls definition `def` with them as its parameters, in `mode`. See 7.5. An argument the callee takes as code is compiled as `closure` or `passed`, and so arrives unevaluated.

```cas
def countdown from (n) {
  say n
  if n > 0, countdown from (n - 1)
}
def in root: #play-start = countdown from 3
```
```code
countdown from (n)
    0  block of 2
    2    @print-line
    4      later
    5        hole n
    7    @if
   10      @less
   12        number 0
   14        later
   15          hole n
   18      once
   19        call countdown from (n)
   23          @subtract
   25            later
   26              hole n
   28            number 1
#play-start
    0  call countdown from (n)
    4    number 3
```

### undecided

```
undecided
```

Always faults. A placeholder for ambiguous source, which never occurs in a valid story file.

### again

```
again  [x] -> (any)
```

Evaluates x and forces the result: `force(evaluate(x), mode)`. Generated by the inliner, where a parameter bound to an expression that may return a closure has been replaced by that expression. Here `if` is the library's pattern, and its parameter `test` has been replaced by a variable, which could hold a closure:

```cas
ready is false
def in root: #play-start = if ready, say "Go."
```
```code
#play-start
    0  @if
    3    again
    4      variable 0: ready
    7    @print-line
    9      value template ["Go."]
```

### once

```
once  [x] -> (any)
```

Executes x in `mode`. An enclosing lazy host call won't force the result (7.4). Generated by the inliner.

```cas
def shout (x) {
  say x
  say x
}
def in root: #play-start = if true, shout "Go."
```
```code
shout (x)
    0  block of 2
    2    @print-line
    4      later
    5        hole x
    7    @print-line
    9      later
   10        hole x
#play-start
    0  @if
    3    true
    5    once
    6      call shout (x)
   10        value template ["Go."]
```

### later

```
later  [x] -> (any)
```

`again` with the forcing delayed. As an operand of a `call`, `list` or strict host call, x is evaluated in its turn, but the result is forced only after every operand has been evaluated. This preserves the order that evaluation had before inlining. Anywhere else it is identical to `again`.

```cas
gold is 5
def in root: #play-start = say gold
```
```code
#play-start
    0  @print-line
    2    later
    3      variable 0: gold
```

## 12. Host calls

In source, a host call is written `@name(operand, operand)`. An entry looks like this:

```
poke  pointer value  [writes]
```

* `?` marks an optional operand, and `...` a repeated one.
* `->` gives the type of the result. If there is none, the result is nothing.
* `[lazy]`: operands are executed as the entry describes, and not beforehand. See 7.4.
* `[writes]`: modifies the state, so faults during parsing. See 8.4.
* `[eval only]`: faults in assert mode.
* `[retract]`: permitted in retract mode.

An entry can say how the call answers each of the questions in 1.2. For one that it doesn't mention:

* **assert**: the same as evaluate, or a fault if it is marked `[eval only]`.
* **retract**, **locate**: a fault.
* **inspect**: a requirement that is implied only by the same call with the same operands.
* **search**: nothing, so every object has to be tested.

When `parse-number`, `type`, `template`, `equal` or `nth` is inspected and its operands are constants, the result is worked out and used in its place.

Operand conventions:

* `text` accepts any value, and renders it.
* `list` accepts nothing, as an empty list.
* `code`, `test` and `body` are closures, called by the instruction.
* Any other mismatch of type, or a missing operand, faults.

In source, `{ ... }` is a closure and `[a, b]` is a list. The items of a list in brackets are evaluated, so a list with closures in it is written `@list({ ... }, { ... })`. Section 6 describes the examples.

### 12.1 Constants, text and construction

### nothing, true, false

```
nothing -> (nothing)
true -> (bool)
false -> (bool)
```

Source forms only. They compile to the core opcodes with the same names.

```cas
say [@type(@nothing()), @true(), @false()]
```
```says
nothing, true, and false
```

### parse-number

```
parse-number  text -> (number)
```

Parses a decimal integer, ignoring surrounding whitespace. Faults if it isn't one, or doesn't fit in 64 bits.

```cas
say @parse-number(" 42 ") + 1
```
```says
43
```
```cas
say @parse-number("many")
```
```fails
"many" is not a number I can hold
```

### template

```
template  parts:list -> (template)
```

Constructs a template. Parts are usually texts and closures. Nothing is rendered yet: `"You have [gold] coins."` compiles to a template of a text, a closure and a text.

```cas
gold is 5
report is a variable
report is @template(@list("You have ", {gold}, " coins."))
gold is 6
say report
```
```says
You have 6 coins.
```

### char-from-code

```
char-from-code  number -> (text)
```

Returns the Unicode character with that code point. Faults if there is none.

```cas
say @char-from-code(233)
```
```says
é
```

### render

```
render  value -> (text)
```

Converts a value to text. See 4.4.

```cas
gold is 5
report is a variable
report is @render("You have [gold] coins.")
gold is 6
say report
```
```says
You have 5 coins.
```

### concat-text

```
concat-text  value... -> (text)
```

Renders each operand and concatenates the results.

```cas
say @concat-text("a", 1, [2, 3])
```
```says
a12 and 3
```

### list

```
list  value... -> (list)
```

Returns a list of the operands.

```cas
say @count(@list(5, @list(6, 7)))
```
```says
2
```

### current-tokens

```
current-tokens -> (stream)
```

Returns the stream now being executed. The library stores it in order to repeat a command.

```cas
use ministdlib.cai
when typing "echo", say @current-tokens()
```
```play
>echo
#command-startecho#command-end
```

### 12.2 Arithmetic and comparison

### add, subtract, multiply

```
add  a:number b:number -> (number)
subtract  a:number b:number -> (number)
multiply  a:number b:number -> (number)
```

Signed 64-bit arithmetic. Fault on overflow.

```cas
say [@add(2, 3), @subtract(2, 3), @multiply(2, 3)]
```
```says
5, -1, and 6
```
```cas
say @multiply(9223372036854775807, 2)
```
```fails
that number is too big
```

### divide

```
divide  a:number b:number -> (number)
```

Signed integer division, truncating towards zero. Faults if b is zero.

```cas
say @divide(-7, 2)
```
```says
-3
```
```cas
say @divide(1, 0)
```
```fails
you can't divide by zero
```

### remainder

```
remainder  a:number b:number -> (number)
```

Remainder of that division, with the sign of a. Faults if b is zero.

```cas
say [@remainder(7, 2), @remainder(-7, 2)]
```
```says
1 and -1
```

### less

```
less  a:number b:number -> (bool)  [eval only]
```

Returns a < b. The other orderings are made from this and `not`.

```cas
say [@less(1, 2), @less(2, 2)]
```
```says
true and false
```

### equal

```
equal  a b -> (bool)  [eval only]
```

Tests whether two values are equal, as 4.3 defines it.

* **evaluate**: true if they are.
* **inspect**: requires `a` to be `b`, in either order. If `b` is an object, this implies `is-instance` for each of its classes. If `b` is a constant and `a` is the variable that `find-triggers` was asked about, `b` is a value it finds.

```cas
gold is 6
say @equal([1, 2], [1, 2])
say @equal("[gold]", "6")
say @equal(gold, "6")
```
```says
true
true
false
```

### not

```
not  x -> (bool)  [lazy]
```

The opposite of a condition.

* **evaluate**: true if x is false.
* **assert**: retracts x.
* **retract**: asserts x.
* **inspect**: requires x to be false. `not` of `not x` is x, and `not x` implies `not y` if y implies x.

```cas
lit is an adjective
The lamp is an item
The lamp is lit
say @not(the lamp is lit)
@not(the lamp is lit)
say @not(the lamp is lit)
```
```says
false
true
```

### type

```
type  value -> (text)
```

Returns the name of the value's type, as listed in 4.1.

```cas
say [@type(5), @type([5]), @type("5"), @type(item)]
```
```says
number, list, template, and object
```

### 12.3 Control flow

### if

```
if  test then else? -> (any)  [lazy]
```

Chooses between two pieces of code.

* **evaluate**: evaluates `test`, then `then` or `else`, and returns its value. Returns nothing if the test is false and there is no `else`.
* **assert**, **retract**: the test is still evaluated, but the branch is asserted or retracted.
* **inspect**: with no `else`, or one that is always false, requires both `test` and `then`. If `then` is always true, requires `test` or `else`. Otherwise it is implied only by the same `if`.

```cas
say @if(1 < 2, "Yes.", @panic("This isn't executed."))
```
```says
Yes.
```

### while

```
while  test body  [lazy]
```

Repeats some code for as long as a condition is true. Each time, it evaluates `test`, stops if it is false, and asserts `body`. It does this in every mode.

```cas
n is 1
@while(n < 100, n += n)
say n
```
```says
128
```

### run

```
run  x -> (any)  [lazy]
```

Runs x, and if that gives a closure, runs the closure.

* **evaluate**, **assert**, **retract**: does that to x.
* **inspect**, **search**: the same as for x.

```cas
x is 4
@run(x is 5)
say @run(x is 5)
say @run({x + 1})
```
```says
true
6
```

### catch-stop

```
catch-stop  body -> (bool)  [lazy]
```

Asserts `body`, in every mode. Returns true if it completes, or false if it was ended by `stop`. Faults and requests aren't caught.

```cas
finished is @catch-stop({
  say "One."
  @stop()
  say "Two."
})
say finished
```
```says
One.
false
```

### stop

```
stop
```

Unwinds to the innermost `catch-stop`. If there is none, ends the turn.

```cas
use ministdlib.cai
when typing "wait" {
  say "You wait."
  @stop()
  say "This isn't executed."
}
```
```play
>wait
You wait.
```

### panic

```
panic  message:text
```

Raises a fault with this message.

```cas
@panic("the clock has no hands")
```
```fails
the clock has no hands
```

### and

```
and  a b -> (any)  [lazy]
```

Two conditions that must both be true.

* **evaluate**: evaluates a. If it is false, returns false without executing b. Otherwise returns the value of b.
* **assert**: asserts a, then b.
* **retract**: faults, since it can't tell which of them should become false.
* **inspect**: requires both, so it implies whatever either of them does.
* **search**: searches both, and uses the list with the lower rank, or a's if they are equal.

```cas
x is 0
y is 0
say @and(x is 1, @panic("This isn't executed."))
@and(x is 1, y is 2)
say [x, y]
```
```says
false
1 and 2
```

### or

```
or  a b -> (any)  [lazy] [eval only]
```

Two conditions, of which one is enough.

* **evaluate**: evaluates a. If it is true, returns true without executing b. Otherwise returns the value of b.
* **assert**, **retract**: faults, since it can't tell which of them is meant.
* **inspect**: requires either, so it implies only what both of them do.

```cas
say @or(1 < 2, @panic("This isn't executed."))
```
```says
true
```

### fact

```
fact  test make? unmake? -> (any)  [lazy]
```

A condition that can be made true or false, with separate code for each. Most conditions in the library are made with this.

* **evaluate**: evaluates `test` and returns its value.
* **assert**: asserts `make`, or faults if there is none.
* **retract**: asserts `unmake`, or faults if there is none.
* **inspect**, **search**: the same as for `test`.

Nothing checks that `make` does make `test` true.

```cas
closed is a property
The door is an item
def (x) is shut = @fact(x's closed, x's closed is true, x's closed is false)

the door is shut
say @run(the door is shut)
the door is not shut
say @run(the door is shut)
```
```says
true
false
```

### deed

```
deed  test perform? unmake? -> (any)  [lazy]
```

Something that is done, such as an action. It answers every question as `fact` does. The difference is for the compiler: a `fact` makes something so, and a `deed` happens each time it is asserted.

```cas
rung is false
def ringing = @deed(rung, @and(@print-line("Ding!"), rung is true))

ringing
if ringing, say "It has rung."
```
```says
Ding!
It has rung.
```

### assert

```
assert  x -> (any)  [lazy]
```

Asserts x, in every mode. What is in a text is evaluated, so these differ:

```cas
x is 0
say "[x is 5]"
say x
say "[@assert(x is 5)]Done."
say x
```
```says
False
0
Done.
5
```

### 12.4 Pointers

### address-of

```
address-of  x -> (pointer)  [lazy]
```

Locates x: returns a pointer to where it is kept, without reading it. It does this in every mode. These can be located:

* a global variable, or one made by `let`
* `peek` of a pointer, which gives the pointer
* a parameter that holds a pointer, or a closure of anything here
* a call of a definition whose body is anything here

Faults for anything else.

```cas
weight is a property
The box is an item
the box's weight is 5
def load = the box's weight
@poke(@address-of(load), 6)
say the box's weight
```
```says
6
```
```cas
say @address-of(5)
```
```fails
this can be read, but not changed
```

### variable-address

```
variable-address  v:variable -> (pointer)
```

Converts a variable ID to a pointer to that variable. For productions with a parameter of kind `variable`, whose value is the ID and not the contents. Also accepts a pointer to a cell, and returns it unchanged.

```cas
def reset (name: variable) = @poke(@variable-address(name), 0)
score is 7
reset score
say score
```
```says
0
```

### property-address

```
property-address  object:object key:property -> (pointer)
```

Returns a pointer to a property of an object. `key` can also be an object (5.3). `object` can be nothing if the property is in a relation; reading that gives nothing or an empty list.

```cas
weight is a property
The box is an item
@poke(@property-address(the box, weight), 5)
say the box's weight
```
```says
5
```

### peek

```
peek  pointer -> (any)  [retract]
```

Reads what is at a pointer. A property is looked up as in 5.1, so it can be inherited.

* **evaluate**: returns the value. If it is a closure, evaluates that instead.
* **assert**: the same, but a closure is asserted.
* **retract**: retracts a closure, and faults for anything else.
* **locate**: gives the pointer.
* **inspect**: if the pointer is `variable-address` of a known variable, the same as for that variable.

```cas
weight is a property
item's weight is 1
The box is an item
say @peek(@property-address(the box, weight))
```
```says
1
```

### poke

```
poke  pointer value  [writes]
```

Stores the value at the pointer. A closure, or a parameter bound to one, is stored as a closure and not called. Triggers watches.

```cas
x is 3
double is a variable
@poke(@address-of(double), {x * 2})
x is 5
say double
```
```says
10
```

### 12.5 Lists

Indices start at 1. Except for the first four, these return new values and don't modify their operands.

### append, prepend

```
append  pointer value  [writes]
prepend  pointer value  [writes]
```

Add the value to the end or the front of the list at the pointer. O(1), plus a copy if the list is shared, for example with an undo snapshot.

```cas
queue is [1, 2]
@append(@address-of(queue), 3)
@prepend(@address-of(queue), 0)
say queue
```
```says
0, 1, 2, and 3
```

### pop-first

```
pop-first  pointer -> (any)  [writes]
```

Removes the first item of the list at the pointer, and returns it, forced. O(1), as above. Faults if the list is empty.

```cas
queue is [1, 2, 3]
say @pop-first(@address-of(queue))
say queue
```
```says
1
2 and 3
```

### remove

```
remove  pointer value  [writes]
```

Removes the first item equal to the value from the list at the pointer. Does nothing if there is none. O(n).

```cas
queue is [1, 2, 1]
@remove(@address-of(queue), 1)
say queue
```
```says
2 and 1
```

### flatten

```
flatten  lists:list -> (list)
```

Concatenates a list of lists. One level only. Items that are nothing are skipped, and any other non-list faults.

```cas
say @flatten([[1, 2], nothing, [3]])
```
```says
1, 2, and 3
```

### map

```
map  items:list name? body -> (list)  [retract]
```

Does something for each item of a list. Evaluates, asserts or retracts `body` for each, as the `map` itself is, and returns a list of the results. The item is bound to the parameter `name`, or to `it` if no name is given. `for each` compiles to this.

```cas
say @map([1, 2, 3], {@it() * 2})
```
```says
2, 4, and 6
```

### filter

```
filter  items:list name? test -> (list)
```

Returns the items for which `test` is true. The item is bound as in `map`.

```cas
say @filter([1, 5, 9], {@it() > 3})
```
```says
5 and 9
```

### reduce

```
reduce  items:list start so-far item body -> (any)
```

Makes one value from a list. `body` is evaluated for each item, with the value so far bound to the parameter `so-far` and the item to `item`, and what it returns is the value so far for the next. It begins as `start`, which is also the result for an empty list.

```cas
say @reduce([1, 2, 3], 0, "sum", "n", {@add(1, 2)})
```
```says
3
```

### concat-lists

```
concat-lists  list... -> (list)
```

Concatenates its operands.

```cas
say @concat-lists([1, 2], [3], [])
```
```says
1, 2, and 3
```

### count

```
count  items:list -> (number)
```

Returns the length.

```cas
say @count([5, 6, 7])
```
```says
3
```

### nth

```
nth  items:list index:number -> (any)
```

Returns the item at an index, or nothing if it is out of range.

```cas
say @nth([5, 6, 7], 1)
say @type(@nth([5, 6, 7], 4))
```
```says
5
nothing
```

### contains

```
contains  items:list|text value -> (bool)  [eval only]
```

* Of a list: tests whether any item equals the value. O(n).
* Of a text or template: renders both operands, and tests whether the second is anywhere in the first. Case matters. The empty text is in every text.

```cas
say [@contains([5, 6], 6), @contains([5, 6], 7)]
say [@contains("a [5 + 5]", "10"), @contains("parrot", "Parr")]
```
```says
true and false
true and false
```

### slice-from

```
slice-from  items:list index:number -> (list)
```

Returns the items from an index to the end. An index below 1 is taken as 1.

```cas
say @slice-from([5, 6, 7], 2)
```
```says
6 and 7
```

### range

```
range  low:number high:number -> (list)
```

Returns the integers from low to high, inclusive. Empty if high < low. Faults above 1,000,000 items.

```cas
say @range(3, 5)
say @count(@range(5, 3))
```
```says
3, 4, and 5
0
```

### without

```
without  items:list value -> (list)
```

Returns a copy without the first item equal to the value.

```cas
say @without([1, 2, 1], 1)
```
```says
2 and 1
```

### shuffle

```
shuffle  items:list -> (list)  [writes]
```

Returns a random permutation (Fisher-Yates). It writes only the random number generator's state.

```cas
say @sort(@shuffle([1, 2, 3]))
```
```says
1, 2, and 3
```

### sort

```
sort  items:list keys:list? -> (list)
```

Stable ascending sort. If `keys` is given, it must be the same length, and item i is sorted by key i. Keys must be all numbers or all texts. Texts are compared without regard to case.

```cas
say @sort(["pear", "Fig", "apple"])
say @sort(["pear", "Fig", "apple"], [2, 1, 3])
```
```says
apple, Fig, and pear
Fig, pear, and apple
```

### reverse

```
reverse  items:list -> (list)
```

Returns the items in reverse order.

```cas
say @reverse([1, 2, 3])
```
```says
3, 2, and 1
```

### 12.6 English

Exact behaviour is defined by `english.rs`.

### indefinite

```
indefinite  noun:text -> (text)
```

Prefixes `a` or `an`.

```cas
say [@indefinite("apple"), @indefinite("pear")]
```
```says
an apple and a pear
```

### english-list

```
english-list  items:list conjunction:text? -> (text)
```

Renders the items as a list in a sentence. The conjunction is "and" by default.

```cas
say @english-list([1, 2])
say @english-list([1, 2, 3], "or")
```
```says
1 and 2
1, 2, or 3
```

### possessive

```
possessive  name:text plural:bool -> (text)
```

Appends `'s`, or `'` if `plural` is true and the name ends in s.

```cas
say [@possessive("guard", false), @possessive("guards", true)]
```
```says
guard's and guards'
```

### singular-verb, plural-verb

```
singular-verb  verb:text -> (text)
plural-verb  verb:text -> (text)
```

Convert between third person singular and plural.

```cas
say [@singular-verb("take"), @plural-verb("takes")]
```
```says
takes and take
```

### mention

```
mention  object
```

Moves the object to the end of `mentioned`, from which pronouns are resolved. Does nothing during parsing, or if the operand isn't an object.

### mentioned

```
mentioned -> (list)
```

Returns the recently mentioned objects, latest first.

```cas
The lamp is an item
The coin is an item
@mention(the lamp)
@mention(the coin)
say @mentioned()
```
```says
coin and lamp
```

### last-number

```
last-number -> (number?)
```

Returns the last number rendered directly into the text being printed, or nothing if there hasn't been one. Each `print` or `print-line` starts with none, and has its own if it happens inside another. Numbers in text made by `render`, or by anything else that renders its operands, don't count outside it. It isn't part of the world.

```cas
say "[3] and [@last-number() + 1]"
```
```says
3 and 4
```

### make-plural

```
make-plural
```

Only for code in a template. When the code returns, the noun at the end of the text rendered so far is made plural, by `nouns` in the world if that has it, and otherwise by the usual rules of English. A capital is kept.

```cas
say "Two box[@make-plural()]"
```
```says
Two boxes
```

### read-only

```
read-only -> (bool)
```

Returns true if writes are forbidden at present (8.4). Library code uses it to skip updating internal state, such as which `[one of]` text comes next.

```cas
use ministdlib.cai
when typing "look", say @read-only()
```
```play
>look
false
```

### 12.7 Declarations and objects

### declare-variable

```
declare-variable  name:text initial  [writes]
```

Creates a global variable. Does nothing if it already exists. Faults if the name belongs to an object or property.

```cas
@declare-variable("gold", 5)
say gold
```
```says
5
```

A story would usually make a pattern for the declaration pass, and one for the same line as a statement:

```cas
def in declaration: we have (n: digits) (name: fresh) = @declare-variable(name, @parse-number(n))
def we have (n: digits) (name: variable) = nothing
we have 5 coins
say coins
```
```says
5
```

### declare-property

```
declare-property  name:text adjective:bool? -> (property)  [writes]
```

Creates a property, or finds the existing one, and returns it. Faults if the name belongs to something else.

If `adjective` is true, the property is only for true and false. That makes no difference to what it can hold, but a production of the level `comparison` in `phrase` doesn't match if it compares the property, whether on its own or an object's, with a numeral, a quoted text or an object's name, or has `<`, `>`, `<=` or `>=` in it. The same is so of comparing the result of a production of that level whose only word is `is`, `contains`, `<`, `>`, `<=` or `>=`. So in `count of items where lit > 0` the condition ends at `lit`, and in `count of items where hull > 3 > 0` it ends at `3`.

```cas
@declare-property("colour")
item's colour is "grey"
say item's colour
```
```says
grey
```

### declare-object

```
declare-object  name:text -> (object)  [writes]
```

Creates an object, or finds the existing one, and returns it. A leading article is removed. If there was none, the object's `article` is set to empty text, and if it was `some`, to that. Returns nothing if the name belongs to a variable, and faults if it belongs to a property.

```cas
say @declare-object("a red pen")
say @proper(red pen)
@declare-object("Bob")
say @proper(Bob)
```
```says
red pen
false
true
```

### declare-if-set

```
declare-if-set  name:text  [writes]
```

Compiler use only. Proposes a global variable. It is created at the end of the declaration pass if the name is still unused and the statement parses as an assignment to it. Implements `gold is 5` at the top level.

```cas
def in declaration: (name: fresh) holds (value: rest) = @declare-if-set(name)
def at comparison: (where: closure) holds (value) = @fact(@equal(where, value), @poke(@address-of(where), value))
gold holds 5
say gold
```
```says
5
```

### declare-verb

```
declare-verb  name:text -> (object)  [writes]
```

`declare-object`, and also registers the object in `verbs` under that name, so that the parser recognises it as an action or event.

```cas
say @declare-verb("singing")
```
```says
singing
```

### declare-relation

```
declare-relation  name:property inverse name-many:bool inverse-many:bool loops:bool -> (property)  [writes]
```

Makes two properties a relation (5.2), and returns the inverse. `name` can also be an object used as a key (5.3); links already stored under it are kept. `inverse` is a property, the same property for an undirected relation, or nothing, which creates one with no entry in `names`. Does nothing if the same relation exists. Faults if any object already has either property, if either is in another relation, or if an undirected relation has different ends or has `loops` false.

```cas
holder and held are properties
@declare-relation(holder, held, false, true, true)
The box is an item
The coin is an item
the coin's holder is the box
say the box's held
```
```says
coin
```

### instantiate

```
instantiate  class:object -> (object)  [writes]
```

Creates an object whose class is `class`, with the same name, and returns it.

```cas
made is @instantiate(item)
say made
say @run(made is item)
```
```says
item
false
```

### set-class

```
set-class  object:object class:object -> (object)  [writes]
```

Sets the object's class, and returns the object. Faults if this would create a cycle.

```cas
weapon is a class
weapon's description is "Sharp."
The sword is an item
@set-class(the sword, weapon)
say the sword's description
```
```says
Sharp.
```

### is-instance

```
is-instance  object class -> (bool)  [eval only]
```

Tests whether an object is of a class.

* **evaluate**: true if `object` is `class`, or inherits from it directly or indirectly. False if either isn't an object.
* **inspect**: implies the same test for every class that `class` inherits from. This is how a rule about a crown goes before one about any treasure.

```cas
weapon is a subclass of item
The sword is a weapon
say [@is-instance(the sword, item), @is-instance(item, the sword)]
```
```says
true and false
```

### instances

```
instances  class:object -> (list)
```

Returns every object that inherits from `class`, directly or indirectly, except `class` itself. Subclasses are included, since they are objects.

```cas
weapon is a subclass of item
The sword is a weapon
say @instances(item)
```
```says
weapon and sword
```

### it, set-it

```
it -> (any)
set-it  object:object -> (object)  [writes]
```

Read and write the `it` register (5.4). `set-it` returns its operand.

```cas
The lamp is an item
The coin is an item
say @it()
@set-it(the lamp)
say @it()
```
```says
coin
lamp
```

### name

```
name  object:object -> (text)
```

Returns the object's display name, without an article.

```cas
The red pen is an item
say @name(the red pen)
```
```says
red pen
```

### proper

```
proper  object:object -> (bool)
```

Returns whether the object takes no article, which is when its `article` is empty text (5.1).

```cas
The sword is an item
Excalibur is an item
say [@proper(the sword), @proper(Excalibur)]
```
```says
false and true
```

### rename

```
rename  object:object name:text  [writes]
```

Sets the display name, as writing the property `name` does. The identifier used in source is unaffected.

```cas
The sword is an item
@rename(the sword, "Excalibur")
say the sword
```
```says
Excalibur
```

### alias

```
alias  object:object name:text  [writes]
```

Adds a name by which the player can refer to the object. For source, see `declare-alias`.

```cas
use stdlib.cai
The den is a room
play begins here
The coin is an item in the den
@alias(the coin, "money")
```
```play
>take money
Taken.
```

### random

```
random  low:number high:number -> (number)  [writes]
```

Returns a uniformly distributed integer from low to high, inclusive. Faults if high < low.

```cas
roll is @random(1, 6)
say @and(roll >= 1, roll <= 6)
```
```says
true
```

### 12.8 Parsing

### define

```
define  nonterminal:text pattern:text body level:text? guard:text? test? strict?  [writes]
```

Adds a production. `when typing` compiles to this, and so does a `def` inside other code.

* `pattern` has its parameters in square brackets. `\[` is an ordinary bracket.
* `level` is the name of a precedence level. If it is missing or empty, the level is worked out from the pattern, as for a `def`.
* `guard` is the text of a guard, beginning with `provided` or `when`, and `test` is the same as a closure. The text can end with `instead` after a `when`. The text is part of what identifies the production, since a closure has no text of its own. If it is missing or empty, there is no guard.

Replaces the production with the same pattern and guard, if there is one, and everything already compiled to use that one then uses the new one. If there is none, and `strict` is true, it faults. Also faults if the existing body is a property and `body` is anything else, since it is the verb of a relation.

A `def` at the top level of a file has the same effect, with two differences. The body and the guard are kept as source, and compiled once every production in the file is known. And a second production with the same pattern and guard is an error, unless it is a `replace def`.

```cas
use ministdlib.cai
@define("command", "jump", {say "You jump."})
when typing "warm up" {
  def in command: stretch (n: number) provided n > 1 = say "You stretch [n] times."
}
```
```play
>jump
You jump.
>warm up
>stretch 3
You stretch 3 times.
```

### use

```
use  file:text  [writes]
```

Compiles and runs a source file. Does nothing if identical source has been loaded before.

```cas
@use("numbers.cai")
def spell (n: number) = say n
spell twenty one
```
```says
21
```

### tokenize

```
tokenize  text -> (stream)
```

Converts text to a stream, translating `#name` to a metacharacter as in source code. Typed input isn't given this treatment, so executing a tokenised input line gives the player access to whatever `root` allows source to do.

### execute

```
execute  stream -> (any)
```

Parses the stream with `root` as the start symbol, and asserts the result. In a quoted text, `\#` stands for an ordinary `#`, which `tokenize` then translates:

```cas
use ministdlib.cai
when typing "jump", say "You jump."
when typing "hop", @execute(@tokenize("\#command-start jump \#command-end"))
```
```play
>hop
You jump.
```

### retry

```
retry  report:list choice -> (any)
```

Takes a parse failure report (8.5), replaces tokens 5 to 6 of its stream with one token representing `choice`, and executes the result. After "Which do you mean?", this reruns the command with the chosen object. This story always chooses the first:

```cas
use stdlib.cai
The den is a room
play begins here
The red coin is an item in the den
The blue coin is an item in the den
replace def misunderstand (report) = @retry(report, first of choices of report)
```
```play
>take coin
Taken.
>i
You are carrying a red coin.
```

### split-command

```
split-command  command:closure -> (list)
```

Splits a parsed command that has several objects in one parameter, as `take lamp and coin` does. Returns a list of pairs `[object, closure]`, where the closure performs the command on that object alone. Returns nothing if there was only one object. For `all`, objects used elsewhere in the command are left out.

```cas
use stdlib.cai
The den is a room
play begins here
The coin is an item in the den
The lamp is an item in the den
when typing "point at [x: each visible]", say "You point."
replace def obey (line) {
  for each pair in @split-command(line) {
    say first of pair
    @run(last of pair)
  }
}
```
```play
>point at coin and lamp
coin
You point.
lamp
You point.
```

### 12.9 Conditions and rules

### with-it

```
with-it  value code -> (any)  [retract]
```

Runs some code about something. `it` is set to the value while the code runs, and then put back.

* **evaluate**, **assert**, **retract**: does that to `code`.
* **inspect**: the same as for `code`, with `it` as the value.
* **search**: the same, if the value is what is being searched for. Otherwise nothing.

```cas
say @with-it(4, {@it() + 1})
```
```says
5
```

### bind-name

```
bind-name  name:text -> (bool)
```

Stores the item (5.4) under a name, for the `using` opcode to bind. Always returns true, so it can be placed in a condition without affecting the result. `someone (called thief)` compiles to a test that the item is a person, joined by `and` to `bind-name("thief")`.

* **inspect**: true, so a name makes no difference to which rule goes first. Code inspected after it knows what the name stands for.

```cas
def at comparison: it is called (name: naming) = @bind-name(name)
def check (x) = @with-it(x, {if @it() > 3 and it is called n, say "[n] is more than 3."})
check 2
check 4
```
```says
4 is more than 3.
```

### find

```
find  items:list test -> (any)  [eval only]
```

Returns the first item for which `test` is true, with `it` set to the item. Returns nothing if there is none.

```cas
say @find([1, 5, 9], {@it() > 3})
```
```says
5
```

### find-triggers

```
find-triggers  test:closure variable:pointer -> (list)
```

Static analysis: finds which values of a variable could make a condition true, without calling it. The condition is inlined as in 7.8 and searched for comparisons of the variable with a constant. Returns a list of pairs `[value, tag]`, one for each alternative.

* `value` is what the variable must equal, or nothing if it isn't constrained.
* `tag` is the operand of a `trigger-tag` in that alternative, or nothing.

```cas
x is 0
y is 0
def show (test) {
  for each pair in @find-triggers(test, @address-of(x)) {
    say "value: [first of pair], tag: [last of pair]"
  }
}
show {x is 1 or x is 2}
show {x is 3 and @trigger-tag("late")}
show {y > 5}
show {x is 1 and x is 2}
```
```says
value: 1, tag: 
value: 2, tag: 
value: 3, tag: late
value: , tag: 
```

An empty list means the condition can never be true. The library uses this to index each rule by the actions that could trigger it, so that only those rules are tested.

### find-past-triggers

```
find-past-triggers  test:closure variable:pointer -> (list)
```

The same analysis inside a condition's `search-history` calls, for those that search the whole history of completed actions. Returns the values the variable is compared with there.

```cas
act is ""
def tested = @search-history("done", 0, @list(@address-of(act)), {act is "take"})
say @find-past-triggers({tested}, @address-of(act))
```
```says
take
```

### trigger-tag

```
trigger-tag  tag -> (bool)
```

Returns true. Its only purpose is to be found by `find-triggers`.

```cas
x is 0
found is @find-triggers({x is 3 and @trigger-tag("late")}, @address-of(x))
say last of first of found
```
```says
late
```

### run-rules

```
run-rules  rules:list general-first:bool -> (bool)
```

Runs a rulebook. Each rule is a list `[test, body, instead]`: two closures and a bool.

1. Evaluate every test. Discard the rules whose test is false.
2. Sort the rest from most to least specific: A precedes B if A's test implies B's (7.8). Otherwise their order in the list is kept, and the library puts the newest first.
3. If a rule has `instead` set, discard every rule after it.
4. Assert the bodies in that order, or in reverse if `general-first` is true.

Returns whether a rule with `instead` applied. No test is evaluated after a body has run.

```cas
x is 1
y is 1
def rules (instead) = @list(@list({x > 0}, {say "general"}, false), @list({x > 0 and y > 0}, {say "specific"}, instead))
@run-rules(rules false, false)
say "And the other way round:"
@run-rules(rules false, true)
say "And with instead:"
say @run-rules(rules true, false)
```
```says
specific
general
And the other way round:
general
specific
And with instead:
specific
true
```

### watch

```
watch  test body  [writes]
```

Registers a watch (7.7): `body` is asserted each time `test` changes from false to true.

```cas
x is 0
@watch({x > 5}, {say "[x] is over 5."})
@begin-watching()
for each n in [6, 7, 1, 8], x is n
```
```says
6 is over 5.
8 is over 5.
```

### watch-each

```
watch-each  test body  [writes]
```

Registers a watch that is evaluated separately for every object, with `it` set to the object in both `test` and `body`.

```cas
lit is an adjective
The lamp is an item
The torch is an item
@watch-each({@it() is lit}, {say "[@it()] lights up."})
@begin-watching()
The torch is lit
The lamp is lit
```
```says
Torch lights up.
Lamp lights up.
```

### begin-watching

```
begin-watching  [writes]
```

Activates watches and memories. Until this is executed, writes don't trigger them. The library calls it once the story has been initialised.

```cas
x is 0
@watch({x > 5}, {say "[x] is over 5."})
x is 6
x is 0
@begin-watching()
x is 7
```
```says
7 is over 5.
```

### 12.10 History

### turn

```
turn -> (number)
```

Returns the turn counter.

```cas
use ministdlib.cai
when typing "time", say @turn()
```
```play
>time
1
>time
2
```

### record-action

```
record-action  succeeded:bool action:list  [writes]
```

Adds an entry to the action history, or updates the entry with an equal list. Stores the current turn as the last attempt and, if `succeeded` is true, as the last success. The library's lists are `[action, actor, object, second object]`. The next example uses `[action, object]`.

### search-history

```
search-history  which:text since:number variables:list test -> (bool)  [eval only]
```

Tests whether any past action satisfies a condition. `variables` is a list of pointers to global variables, one for each element of the recorded lists. For each entry whose last success was on turn `since` or after:

1. Store the entry's elements in the variables.
2. Evaluate `test`.
3. Restore the variables.

Returns true at the first success. If `which` is "tried", the last attempt is used in place of the last success. An action equal to the variables' current values is tested first, then the rest from the latest.

* **inspect**: implies another `search-history` with the same `which` and `since`, if its `test` implies the other's. Having taken a crown implies having taken a treasure.

```cas
act is ""
what is ""
def past (which) (test) = @search-history(which, 0, @list(@address-of(act), @address-of(what)), test)

@record-action(true, ["take", "coin"])
@record-action(false, ["take", "moon"])
say past "done" {act is "take" and what is "coin"}
say past "done" {act is "take" and what is "moon"}
say past "tried" {act is "take" and what is "moon"}
```
```says
true
false
true
```

### just-happened

```
just-happened  test:closure -> (bool)  [eval only]
```

Evaluates `test`. Returns true if it is true and a `search-history` inside it was satisfied by the current action, the one the variables hold now. Distinguishes "the player has just taken the crown" from "took it at some time".

* **inspect**: the same as for `test`.

```cas
act is ""
def taken = @search-history("done", 0, @list(@address-of(act)), {act is "take"})

@record-action(true, ["take"])
act is "drop"
say [@run(taken), @just-happened({taken})]
act is "take"
say [@run(taken), @just-happened({taken})]
```
```says
true and false
true and true
```

### was-true-since

```
was-true-since  object:object memory:number turn:number -> (bool)  [eval only]
```

Returns true if a memory's condition (7.7) is true of the object now, or was at any time since that turn. `memory` is an index assigned by the compiler. Implements `the lamp was lit`.

```cas
lit is an adjective
The lamp is an item
def at comparison: (x) was once (fact: closure kept past phrase) = @was-true-since(x, fact, 0)
@begin-watching()
say @run(the lamp was once lit)
The lamp is lit
The lamp is not lit
say @run(the lamp was once lit)
```
```says
false
true
```

### past-of

```
past-of  action:object participle:text  [writes]
```

Registers an irregular past participle for an action, so that `has shewn` parses as `showing`.

```cas
use stdlib.cai
The den is a room
play begins here
singing is an action of person
def call (action) done (word) = @past-of(action, word)
call singing done "sung"

when typing "sing", player.sing
when singing, say "La."
when typing "bow", if the player has sung, say "They clap." else say "Silence."
```
```play
>bow
Silence.
>sing
La.
>bow
They clap.
```

### 12.11 Output and host requests

### print-line

```
print-line  value
```

Renders the value to the output, followed by a newline.

```cas
@print-line([1, 2])
```
```says
1 and 2
```

### print

```
print  value
```

Renders the value to the output.

### end-line

```
end-line
```

Outputs a newline, unless the output is empty or already ends with one.

```cas
@print("One, ")
@print("two.")
@end-line()
@end-line()
@print-line("Three.")
```
```says
One, two.
Three.
```

### begin-turn

```
begin-turn
```

Increments the turn counter, and marks the current line as a turn for undo. Permitted during parsing.

```cas
say @turn()
@begin-turn()
say @turn()
```
```says
0
1
```

### fix-random-seed

```
fix-random-seed  [writes]
```

Sets `fixed_dice`, so that play always starts with seed 1. For testing.

```cas
use ministdlib.cai
@fix-random-seed()
when typing "roll", say @random(1, 6)
```
```play
>roll
4
```

### undo, restart, quit, save, restore

```
undo  [writes]
restart  [writes]
quit  [writes]
save  [writes]
restore  [writes]
```

End the turn, and request that operation from the host (section 9). Code after them isn't executed.

```cas
use ministdlib.cai
score is 0
when typing "add" {
  score += 1
  say score
}
when typing "take that back", @undo()
when typing "start over", @restart()
when typing "leave", @quit()
when typing "remember this", @save()
when typing "go back", @restore()
```
```play
>add
1
>add
2
>take that back
Undone.
>add
2
>start over
>add
1
>leave
```

### input

```
input -> (text)  [writes]
```

Passes any pending output to the host, blocks until the host supplies a line, and returns it with surrounding whitespace removed. The line isn't parsed. Execution then continues within the same turn, so undo returns to before the whole turn. If there is no more input, requests `quit`. Faults if the host doesn't support it, as during compilation.

```cas
use ministdlib.cai
when typing "sign" {
  say "What name?"
  say "Signed, [@input()]."
}
```
```play
>sign
What name?
>Viv
Signed, Viv.
```

### 12.12 Text contents

### characters

```
characters  text -> (list)
```

Renders the operand and returns a list of its Unicode characters, each as a text. An accent that is a character of its own is separate from its letter.

```cas
say @count(@characters("Hello."))
say @characters("a [1 + 1]")
```
```says
6
a,  , and 2
```

### join

```
join  items:list separator:text -> (text)
```

Renders each item and concatenates the results, with the separator between them. The result for an empty list is an empty text.

```cas
say @join([1, 2, 3], "-")
say @join(@reverse(@characters("parrot")), "")
```
```says
1-2-3
torrap
```

### uppercase, lowercase

```
uppercase  text -> (text)
lowercase  text -> (text)
```

Renders the operand and converts it with the Unicode case mappings, which can change its length.

```cas
say @uppercase("Straße [1 + 1]")
say @lowercase("HELLO")
```
```says
STRASSE 2
hello
```

### split

```
split  text separator:text -> (list)
```

Renders both operands, and returns a list of the pieces of the first that are between occurrences of the second. Case matters. Pieces can be empty, and there is always one more of them than there are separators. If the separator is the empty text, the result is that of `characters`. `join` with the same separator always gives the text back.

```cas
say @split("red, green, blue", ", ")
say @count(@split(",a,", ","))
```
```says
red, green, and blue
3
```

### replace

```
replace  text old:text new:text -> (text)
```

Renders the operands, and replaces every occurrence of `old` with `new`, from left to right. Case matters. What has been put in isn't searched again. If `old` is the empty text, nothing is replaced.

```cas
say @replace("the cat sat", "at", "og")
```
```says
the cog sog
```

### trim

```
trim  text -> (text)
```

Renders the operand and removes whitespace from both ends.

```cas
say "<[@trim("  two words ")]>"
```
```says
<two words>
```

### number-or-nothing

```
number-or-nothing  text -> (number|nothing)
```

The same as `parse-number`, but returns nothing where that would fault. Test the result with `is nothing`, since 0 is false.

```cas
say @number-or-nothing(" 42 ") + 1
say @type(@number-or-nothing("many"))
```
```says
43
nothing
```

### 12.13 Classes

### declare-owner

```
declare-owner  property class:object  [writes]
```

Restricts a property to instances of a class. Called again for the same property, it adds another class. Setting the property on any other object to a value other than nothing or false then faults. In compilation that is reported once everything has been read, with the line that set it, so the class can be declared later. Reading it isn't restricted.

```cas
card is a class
suit is a property
@declare-owner(suit, card)
The ace is a card
The mat is an item
the ace's suit is "spades"
say @type(the mat's suit)
the mat's suit is "hearts"
```
```fails
"suit" belongs to cards, and the mat isn't one
```

### declare-noun

```
declare-noun  noun:text plural:text  [writes]
```

Gives a noun a plural for `make-plural` to use. If the noun is the name of a class, or later becomes one, this also does what `declare-plural` does.

```cas
@declare-noun("cherub", "cherubim")
say "Two cherub[@make-plural()]"
```
```says
Two cherubim
```

### declare-plural

```
declare-plural  class:object plural:text? -> (object)  [writes]
```

Gives a class a second name, which is looked up in source only when nothing else has that name. Without a plural, the usual English one is worked out. Returns the class. `card is a class` compiles to a call of this and `declare-object`.

```cas
goblin is a class
@declare-plural(goblin, "warband")
Grik is a goblin
compile {
  say @instances(goblins)
}
```
```says
Grik
```

### 12.14 Links

### link-address

```
link-address  from by to -> (pointer)
```

Returns a pointer to the value carried by a link (5.2). `by` is a relation, which can be an object used as a key. If it is `ends[1]`, the pointer is to the same value as from the other end. If either object is nothing, reading the pointer gives nothing and writing it faults. Writing nothing removes the value.

```cas
road is a property
@declare-relation(road, road, true, true, true)
Leeds is an item
York is an item
Leeds's road is [York]
@poke(@link-address(Leeds, road, York), 25)
say @peek(@link-address(York, road, Leeds))
```
```says
25
```

### link-values

```
link-values  from -> (list)
```

Returns the values carried by the links from an object, in any relation, without duplicates. A directed link counts only from the object at the start of it. Empty for nothing.

```cas
road is a property
@declare-relation(road, road, true, true, true)
Leeds is an item
York is an item
Leeds's road is [York]
@poke(@link-address(Leeds, road, York), 25)
say @link-values(York)
```
```says
25
```

### path

```
path  from to by:list cost -> (any)
```

Finds the cheapest path between two objects along the links of any of the relations in `by`, using Dijkstra's algorithm. Returns `[cost, steps]`, where each step is `[relation, object it leads to]`, or nothing if there is no path. The path from an object to itself costs 0 and has no steps. If either object is nothing, returns nothing.

`cost` is run at most once for each link in each direction, with `it` bound to `[relation, from, to]`. It must return a number, or nothing or false for a link that can't be followed. A negative number faults. Of paths with equal cost, the one found first is returned; relations are tried in the order of `by`, and links in the order of their list.

```cas
road is a property
@declare-relation(road, road, true, true, true)
Leeds is an item
York is an item
Hull is an item
Leeds's road is [York, Hull]
York's road contains Hull
def toll (link) = if @nth(link, 2) is Leeds and @nth(link, 3) is Hull {90} else {30}
found is @path(Leeds, Hull, [road], {toll it})
say @nth(found, 1)
each of @nth(found, 2) as step, say @nth(step, 2)
```
```says
60
York
Hull
```

### 12.15 Names in source

### declare-alias

```
declare-alias  object:text written:text  [writes]
```

Gives an object a second name in source, which is looked up only when nothing else has that name. `object` is the name of the object, which may be declared later. If there is never an object of that name, or if the alias is given to several, the alias means nothing. `written` is the alias as it is in source, in its quotes. If it isn't in quotes, or has a hole in it, this does nothing.

For the player's half, see `alias`. `the lamp is also called "light"` is this in the declaration pass and `alias` as a statement.

```cas
def in declaration: (object: fresh) aka (word: line) = @declare-alias(object, word)
def (object) aka (word) = nothing
The lamp is an item
the lamp aka "light"
say the light
```
```says
lamp
```

### 12.16 Where to look

### begin-from

```
begin-from  test subject rank:number list:list -> (any)  [lazy] [retract]
```

A condition that says where to look for what it is true of. It promises that whenever `test` is true, `subject` is in `list`, and nothing checks that.

* **evaluate**, **assert**, **retract**: does that to `test`. The other operands aren't executed.
* **inspect**: the same as for `test`.
* **search**: gives `list` and `rank`, if `subject` is what is being searched for.

### beginning

```
beginning  test:closure -> (any)  [eval only]
```

Finds a list that contains every object for which `test` could be true, without testing any. Returns nothing if `test` doesn't give one.

The item (5.4) is set to a value that is equal to nothing else, and the code of `test` is searched:

* `begin-from`: if `subject` evaluates to that value, this gives `list` and `rank`. Otherwise it gives nothing.
* `with-it`: if its value is that one, its closure, with `it` set to it. Otherwise nothing.
* `and`: the operand with the lower rank, or the first if they are equal.
* `run`, `fact`, `deed`: the first operand.
* A call is searched in the body of its production, with its operands evaluated as usual. A routine with several versions gives nothing.
* A hole that holds a closure is searched in the closure, and a block of one expression in the expression.
* Anything else gives nothing, and so does anything that faults. As during parsing (8.4), the state can't be modified.

```cas
def (x) is even = @begin-from(x mod 2 is 0, x, 2, [2, 4, 6, 8])
def (x) is small = @begin-from(x < 4, x, 1, [1, 2, 3])
say @beginning({@item() is even})
say @beginning({@item() is even and @item() is small})
say @type(@beginning({@item() is even or @item() is small}))
say @type(@beginning({5 is small}))
```
```says
2, 4, 6, and 8
1, 2, and 3
nothing
nothing
```

### 12.17 What a command is about

### command-objects

```
command-objects  command:closure -> (list)
```

Returns the objects that the player named in a parsed command, in the order of its parameters. An object named with a pronoun counts, and so does one in a parameter of a production that fills one of the command's own. The command isn't executed.

```cas
use stdlib.cai
The den is a room
play begins here
The coin is an item in the den
The lamp is an item in the den
when typing "rub [x: visible] on [y: visible]", say "Rub."
replace def obey (line) = say @command-objects(line)
```
```play
>rub coin on the lamp
coin and lamp
```

### 12.18 Tests of text

See also `equal` and `contains`.

### starts-with, ends-with

```
starts-with  text start:text -> (bool)  [eval only]
ends-with  text end:text -> (bool)  [eval only]
```

Renders both operands, and tests whether the first begins or ends with the second. Case matters. Every text starts and ends with the empty text.

```cas
say [@starts-with("parrot", "par"), @starts-with("parrot", "Par")]
say [@ends-with("[5 + 5] coins", "coins"), @ends-with("parrot", "par")]
```
```says
true and false
true and false
```

### is-empty

```
is-empty  items:list|text -> (bool)  [eval only]
```

Tests whether a list has no items, or whether a text or template renders as the empty text. Unlike the truth of a template (4.2), this renders it.

```cas
blank is ""
say [@is-empty([]), @is-empty([1])]
say [@is-empty("[blank]"), @is-empty("[blank].")]
```
```says
true and false
true and false
```

### 12.19 What is being tested

These are for descriptions, which are tests that have code of the author's in them. See 5.4.

### item, with-item

```
item -> (any)
with-item  value code -> (any)  [retract]
```

`item` reads the item, or `it` if there is none. `with-item` runs `code` with the item set to the value, and then puts it back. `it` stays as it was. The code is evaluated, asserted, retracted or inspected as the `with-item` is.

```cas
say @with-it(4, {@with-item(5, {[@it(), @item()]})})
say @with-item(5, {@with-it(4, {[@it(), @item()]})})
```
```says
4 and 5
4 and 4
```

### filter-items, find-item

```
filter-items  items:list test -> (list)
find-item  items:list test -> (any)  [eval only]
```

The same as `filter` and `find`, except that they set the item and leave `it` as it was.

```cas
say @with-it(4, {@filter-items([1, 5, 9], {@item() > @it()})})
say @with-it(4, {@find-item([1, 5, 9], {@item() > @it()})})
```
```says
5 and 9
5
```

### 12.20 Leaving early

### catch-return, return

```
catch-return  exit:pointer body -> (any)  [lazy]
return  value exit:pointer
```

`catch-return` executes `body` in the current mode and returns its value. `return` unwinds to the innermost `catch-return` with the same exit, which then returns `value` instead. An exit is any pointer, and is only compared. If no `catch-return` with that exit is being executed, `return` faults.

```cas
exit is 0
say @catch-return(@address-of(exit), {
  say "One."
  @return(5, @address-of(exit))
  say "Two."
  6
})
```
```says
One.
5
```

The compiler makes both from `return`. A body that has one in it becomes a block with a `let`, whose cell is the exit. It is new each time that the body is executed, so a routine that calls itself has an exit for each call, and a closure made in the body has the exit of the call that made it.

### 12.21 Lines and source in play

### typed-line

```
typed-line -> (text)
```

Returns the last line given to the machine as a command, without the spaces at either end. It is empty before the first, and isn't part of the `World`. A line read by `input` is not a command. Unlike `current-tokens`, it is the same while a parse failure is reported, or a stored command is executed.

```cas
use ministdlib.cai
replace def misunderstand (report) = say "What is [@typed-line()]?"
```
```play
>Wibble  wobble
What is Wibble  wobble?
```

### execute-source

```
execute-source  source:text -> (list)  [writes]
```

Compiles and runs text as a source file: the declaration pass, then its statements, in order. Objects it declares are then set up as those of the story were when play began. Returns `[value, mistake]`. `value` is what the last statement returned. `mistake` is nothing, or a text that says what is wrong.

If the text can't be compiled or a statement faults, the `World` is put back to what it was before the instruction, anything printed since is discarded, and `value` is nothing. Output that `input` has already shown stays. `stop`, and requests to the host such as `undo`, pass through it.

```cas
use ministdlib.cai
when typing "run [code: rest]" {
  let result be @execute-source(code)
  if @nth(result, 1) is not nothing, say "Value: [@nth(result, 1)]"
  if @nth(result, 2) is not nothing, say "Mistake: [@nth(result, 2)]"
}
```
```play
>run def doubled (x) = x * 2
>run doubled 4
Value: 8
>run doubled wibble
Mistake: I can't read this from "wibble".
```

### 12.22 Sound

The host plays sounds, if it can, and finds the files. A story can't tell whether it does. A volume is from 0 to 100, and any other is a fault.

### play-sound, stop-sounds

```
play-sound  file:text volume:number  [writes]
stop-sounds  [writes]
```

Ask the host to play a file once, over whatever else is playing, or to stop everything these have started. The requests are passed to it in order, with the output. They aren't part of the `World`.

### play-music

```
play-music  file:text|nothing volume:number  [writes]
```

Sets `music`, which the host plays over and over, in place of what was playing. Nothing means none. The host compares it with what is playing whenever it is given output, so one that is set and replaced within a turn isn't heard, and undo, restart and restore bring back the music there was.

```cas
use ministdlib.cai
when typing "ring" {
  @play-sound("bell.ogg", 50)
  say "Ding."
}
when typing "dance", @play-music("reel.ogg", 100)
when typing "hush" {
  @stop-sounds()
  @play-music(nothing, 0)
  say "Silence."
}
```
```play
>ring
Ding.
>dance
>hush
Silence.
```

### autocomplete-offer

```
autocomplete-offer  name:text|variable about:text|closure?
```

Offers a name to an editor that is completing source. Anywhere else it does nothing. An article at the start of `name` is removed.

It is for the group `autocomplete`. After a source has been read, each of its statements and its libraries' is matched with that group, as in the declaration pass, but with every name already declared. If a name is offered more than once, the first counts, and libraries go before the story.

`about` says what the name is. A closure is run each time a list is wanted. It returns either that text, or a list of how reasonable the name is at that place, from 0 to 100, and the text. 0 leaves the name out, and 50 is usual. While it runs, `it` is what the name means, and `typed-line` is the line before the place. It can't change the `World`. If it faults, or there is no `about`, the kind of name is used: object, property or variable.

Whether a name can go at that place at all isn't for this to say, as the matcher knows.

```cas
def in autocomplete: the spell (name: word) costs (n: digits) = @autocomplete-offer(name, {
  @list(if @ends-with(@typed-line(), "cast") {90} else {10}, "a spell for [n]")
})
def the spell (name: word) costs (n: digits) = say "[name]: [n]"
the spell frotz costs 5
```
```says
frotz: 5
```

## Appendix A. Encoding

Code is stored as bytes, in prefix order: an opcode, its immediates, then its operands, each an instruction itself.

```
instruction = opcode:u8  immediate*  operand*
operand     = instruction
```

The bytes hold the whole tree, so the machine can turn them back into one when it has to look into code.

### Immediates

* **varint**: unsigned, LEB128 (seven bits to a byte, least significant first, high bit set on all but the last).
* **signed varint**: zigzag encoded, `(n << 1) ^ (n >> 63)`, then as a varint.
* **name**, **value**: a varint index into the chunk's name table or value table.

### Chunks

```
struct Chunk { bytes: [u8], names: [name], values: [value] }
```

A definition's code is one chunk. A closure's code is a chunk and an offset into it.

### Encoding of host calls

```
opcode:u8  argc:varint  operand*            strict
opcode:u8  argc:varint  (length:varint operand)*    lazy
```

Lazy host calls have a byte length before each operand, so that operands can be skipped.

## Appendix B. Story file format

Story files (`.cax`) and saves are the same:

1. The bytes `CalmAdventure 29`, then a newline. The number is the format. Readers must reject any other.
2. A Brotli stream.

The decompressed data is a [postcard](https://postcard.jamesmunns.com/wire-format) tuple:

```
names:  [text]        // elsewhere a name is an index into this
calls:  [(u8, text)]  // the opcode of each host call that is used, and its name
chunks: [[u8]]        // each a serialised Chunk; elsewhere, an index into this
world:  [u8]          // a serialised World
```

A host call is identified by its name. Its byte in a file is whatever `calls` says, which can differ from one version to another. A reader that numbers them differently has to renumber the code in each chunk. It must reject a file that uses a host call it doesn't have. The bytes of the core opcodes are the same in every file, and are in `code.rs`.

A chunk refers only to earlier chunks. Postcard encodes integers as in appendix A, a `u8` or bool as one byte, sequences with a varint length first, options as 0 or 1 and the value, structs as their fields in order, and enums as a varint discriminant and the fields. The types are in `world.rs` and `code.rs`.

The format number changes whenever any serialised type or core opcode changes, or a host call becomes lazy or strict. Adding or renumbering host calls doesn't change it.
