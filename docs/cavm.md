# The CalmAdventure Virtual Machine

Specification, format 15.

1. Overview
2. Statistics
3. Comparison with other machines
4. Values
5. Machine state
6. Instruction encoding
7. Execution
8. Parsing
9. Turns, undo and saving
10. Story file format
11. Core opcodes
12. Host calls

The implementation in `src/` is authoritative. `tests/spec.rs` checks opcode numbers, names and flags against it.

## 1. Overview

The CAVM is an expression-tree interpreter with dynamic typing, first-class closures and a built-in parser.

* **Code** is an expression tree, serialised in prefix order: opcode, immediates, then operand expressions. There is no operand stack, no registers, no jumps and no program counter that a program can see.
* **Memory** isn't addressable. State consists of objects, variables and lists, and is only reached through typed values.
* **Input** is parsed by the machine, using grammar productions stored in the story. The compiler uses the same parser.
* **Evaluation** has three modes, so one expression can serve as a test, an assignment and its reverse.

The main loop:

1. Build a token stream, for example from a line of input.
2. Parse it with `root` as the start symbol.
3. Execute the resulting expression.

### Terms

| Here | In the language and its docs |
| --- | --- |
| object | thing |
| class | class; an object used as another's prototype |
| parameter | hole |
| production, nonterminal | pattern, group |
| evaluate, assert, retract | ask, tell, tell not to be so |
| environment | none; what lexical scope refers to |

## 2. Statistics

### Instruction set

| | |
| --- | --- |
| Core opcodes | 23 (0 to 22) |
| Host calls | 110 (32 to 141) |
| Unassigned | 23 to 31, 142 to 255 |
| Mean instruction length | 2.2 bytes, immediates included |
| Deepest expression in the sample stories | 15 |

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
| `guess.cas`, with `ministdlib.cai` | 29 | 1.5 KB | 6.4 KB | 557 B | 267 |
| `bedroom.cas` | 13 | 6.3 KB | 32.8 KB | 10.3 KB | 4,612 |
| `house.cas` | 70 | 7.1 KB | 35.1 KB | 11.4 KB | 5,099 |
| `blackjack.cas` | 98 | 8.0 KB | 37.1 KB | 11.6 KB | 5,257 |
| Generated, 100 rooms, 576 objects | 1,504 | 10 KB | | | |

The standard library accounts for about 6 KB, and the small one for about 1 KB. The generated story is repetitive, so it compresses unusually well. A save contains the whole state, code included: 7.5 KB for `house.cas`.

### Instruction frequency

Static counts in `house.cas`. Core opcodes are 59% of the total, and 83 of the 133 opcodes occur.

| Opcode | Share |
| --- | --- |
| `variable` | 9.6% |
| `value` | 8.2% |
| `thing` | 7.4% |
| `hole` | 6.6% |
| `fact` | 5.5% |
| `call` | 5.3% |
| `once` | 4.3% |
| `later` | 4.0% |
| `equal` | 3.5% |
| `closure` | 3.5% |

### Speed

One Windows desktop, December 2026.

| Operation | Time |
| --- | --- |
| One instruction, on average | about 20 ns |
| Loop iteration: compare, increment a variable | 225 ns |
| The same through a call | 300 ns |
| The same with a list append | 337 ns |
| One call of recursive `fib` | 253 ns |

| Operation | 1 room, 48 objects | 100 rooms, 576 objects |
| --- | --- | --- |
| Load a story file | 0.55 ms | 1.23 ms |
| `look` | 0.043 ms | 0.044 ms |
| `take lamp0` | 0.050 ms | 0.240 ms |
| `north` | 0.031 ms | 0.064 ms |
| Input that fails to parse | 0.017 ms | 0.023 ms |
| Undo snapshot | 0.001 ms | 0.001 ms |
| Compile | 288 ms | 856 ms |

`take` scales with the number of rules on that action, since every condition is evaluated. The generated story has some for each room.

To reproduce:

```
cargo run --release --example census -- games/house.cas
cargo run --release --example bench -- 1 100
```

## 3. Comparison with other machines

The others were not benchmarked. Their entries come from their specifications, except for the last row, which is general knowledge.

| | CAVM | Z-machine | Glulx | T3 (TADS 3) | Å-machine (Dialog) |
| --- | --- | --- | --- | --- | --- |
| Architecture | expression tree | stack and variables | stack and memory | stack | registers, unification |
| Word | typed values, 64-bit integers | 16-bit | 32-bit | typed values, 32-bit integers | 16-bit tagged |
| Opcodes | 133 | 121 over all versions | 150 | 157 | not counted |
| Addressable memory | no | yes | yes | no | partly |
| Maximum story | none set | 128, 256 or 512 KB by version | 4 GB | 32-bit offsets | not checked |
| Memory management | reference counting | manual | manual, with `malloc` | garbage collection | heaps reset on backtracking |
| Parsing | full grammar in the VM | tokeniser and dictionary | in the story | in the story | tokeniser and dictionary |
| Undo | persistent snapshots | state copy | state copy | change log | state copy |
| Implementations | one | many | several | few | several |

**Z-machine.** A conventional 16-bit processor with a built-in object tree, dictionary and text compression. Grammar, rules and the world model are compiled code in each story. The CAVM implements these in the machine, which makes stories smaller and the machine far harder to reimplement. The Z-machine's object tree is fixed; the CAVM's containment is an ordinary pair of inverse properties, declared by the library.

**Glulx.** A 32-bit version of the same idea, with I/O delegated to Glk. It is a general compilation target, which the CAVM isn't. Glulx is versioned for backward compatibility and has feature queries. The CAVM rejects any file whose format number differs from its own.

**T3.** The closest in level: typed values, managed objects and closures, and undo in the VM. Its instruction set is a conventional stack machine's. Undo is a log of changes since each savepoint. The CAVM keeps complete states instead, sharing unmodified parts between them with copy-on-write.

**Å-machine.** Puts Dialog's unification and backtracking into the instruction set, as the CAVM does with evaluation modes and parsing. It is designed to fit 8-bit computers.

**Costs of this design**

* Dispatch is a recursive call per instruction, and parameters are looked up by name, so computation is slow.
* State has no program counter or call stack in it, so saving is only possible between turns, and not while `input` waits.
* The file format mirrors the Rust types, and parts of the behaviour are defined only by the implementation.

**Benefits**

* Undo, save, restart and story files share one mechanism.
* Bytecode decompiles directly to an expression tree (`ca list`).
* Mode errors are found at compile time.
* A fault aborts one turn and can't corrupt memory.

Sources: [Z-Machine Standards Document 1.1](https://inform-fiction.org/zmachine/standards/current/index.html), [Glulx specification](https://eblong.com/zarf/glulx/Glulx-Spec.html), [T3 VM technical documentation](https://www.tads.org/t3doc/doc/techman/t3spec.htm), [Å-machine specification 0.3](https://www.linusakesson.net/dialog/aamachine/aam-specification-0.3.txt) (not the latest).

## 4. Values

### 4.1 Types

```
nothing             the null value
bool
number              i64
text                immutable Unicode string
template            list of parts, concatenated when rendered; optional `it` object
closure             code + environment
thing               object ID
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
thing, property     its name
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
  names: {text: thing | variable | property}
  objects: [Object]
  variables: [value]
  cells: {u64: value}
  properties: [text]              // property names
  inverses: [(property, property)]
  it: value?                      // the implicit subject, see 5.4
  mentioned: [thing]              // for resolving pronouns, latest last, at most 64
  random: u64                     // random number generator state
  seen: {u64}                     // hashes of source files already loaded
  story: u64                      // hash of all source; identifies the story
  fixed_dice: bool                // use a fixed random seed
  verbs: {text: thing}            // action names
  turn: i64
  deeds: [Deed]                   // action history
  memories: [Memory]              // conditions whose history is recorded
  remembered: {(memory, thing): turn}
  watches: [Watch]                // see 7.7
  watching: bool                  // whether watches are active
}

struct Object {
  name: text
  proper: bool                    // a proper name, so takes no article
  aliases: [text]
  parent: thing?                  // its class
  props: {property: value}
}
```

### 5.1 Property lookup

Reading property `p` of object `o`:

1. Search `o`, then its class, then that class's class, and so on. If `p` isn't found, the result is nothing.
2. If the value is a closure, call it with `it` = `o` and return the result.
3. If the value is a template with no `it` object, return it with `it` = `o`.

Writing always sets the property on `o` itself.

### 5.2 Inverse properties

A pair `(one, list)` in `inverses` is kept consistent by the machine. If `a.one = b`, then `b.list` contains `a`.

* Writing `a.one` removes `a` from the old target's list and inserts it in the new target's: at the front during play, or in order of object ID before play.
* `a.one` must be an object or nothing. Writing `b.list` faults.
* Neither is inherited.

The standard library declares `location` and `contents` this way.

### 5.3 Objects as property keys

A property key of `2^30 + n` denotes object `n`. The library stores room exits under direction objects.

### 5.4 `it`

A dynamically scoped register. These set it for the duration of a call and then restore it: property lookup, template rendering, `with-it`, `find`, `watch-each`, and `map` and `filter` when no parameter name is given.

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

## 6. Instruction encoding

```
instruction = opcode:u8  immediate*  operand*
operand     = instruction
```

### 6.1 Immediates

* **varint**: unsigned, LEB128 (seven bits to a byte, least significant first, high bit set on all but the last).
* **signed varint**: zigzag encoded, `(n << 1) ^ (n >> 63)`, then as a varint.
* **name**, **value**: a varint index into the chunk's name table or value table.

### 6.2 Chunks

```
struct Chunk { bytes: [u8], names: [name], values: [value] }
```

A definition's code is one chunk. A closure's code is a chunk and an offset into it.

### 6.3 Host calls

```
opcode:u8  argc:varint  operand*            strict
opcode:u8  argc:varint  (length:varint operand)*    lazy
```

Lazy host calls have a byte length before each operand, so that operands can be skipped.

### 6.4 Example

`guesses += 1`, where `guesses` is variable 3:

```
 0  42 02        poke, argc 2
 2  3e 01 02       address-of, argc 1, operand length 2
 5  06 03            variable 3
 7  2a 02          add, argc 2
 9  06 03            variable 3
11  03 02            number 1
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

Unless an entry says otherwise, a host call does the same when evaluated and asserted, and faults when retracted. The source calls the modes `Ask`, `Tell` and `Untell`.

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
2. then most names matched in full
3. then most guards passed
4. then fewest productions used

An exact tie keeps both parses, as an ambiguity.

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

## 10. Story file format

Story files (`.cax`) and saves are the same:

1. The bytes `CalmAdventure 15`, then a newline. The number is the format. Readers must reject any other.
2. A Brotli stream.

The decompressed data is a [postcard](https://postcard.jamesmunns.com/wire-format) tuple:

```
names:  [text]        // elsewhere a name is an index into this
chunks: [[u8]]        // each a serialised Chunk; elsewhere, an index into this
world:  [u8]          // a serialised World
```

A chunk refers only to earlier chunks. Postcard encodes integers as in 6.1, a `u8` or bool as one byte, sequences with a varint length first, options as 0 or 1 and the value, structs as their fields in order, and enums as a varint discriminant and the fields. The types are in `world.rs` and `code.rs`.

The format number changes whenever any serialised type changes, or a host call is added, removed or renumbered.

The packer transforms the compiler's output:

* Small definitions are inlined. Only this produces `again`, `once` and `later`.
* Unreachable definitions are emptied, but keep their index.
* Source text is removed.
* `--release` also removes headings, file names and line numbers, and clears `fixed_dice`.

If a story can compile source at run time, nothing is removed as unreachable. That is so if it uses `tokenize`, `match` or `use`, or has a parameter that accepts any expression in a command.

## 11. Core opcodes

Each entry gives the opcode, its name, its immediates, and its operands in brackets. `mode` is the mode the instruction is executed in. Names are as `ca list` prints them.

### nothing, false, true

```
0  nothing -> (nothing)
1  false -> (bool)
2  true -> (bool)
```

Return the constant.

### number

```
3  number  n:signed-varint -> (number)
```

Returns the constant n.

### value

```
4  value  v:value -> (any)
```

Returns a constant from the chunk's value table.

### thing

```
5  thing  id:varint -> (thing)
```

Returns a reference to an object.

### variable

```
6  variable  id:varint -> (any)
```

Loads a global variable and forces it: `force(variables[id], mode)`.

### hole

```
7  hole  name -> (any)
```

Loads a parameter or a `let` variable and forces it: `force(lookup(name), mode)`. Faults if the name is unbound.

### held

```
8  held  7 name -> (any)
```

Loads a parameter without forcing it, so a closure is returned as a closure. If the name is a `let` variable, returns a new closure that reads it, since cells are never exposed. Faults if the name is unbound.

The 7 is a `hole` opcode. That closure's code is the `hole` instruction embedded here.

### passed

```
9  passed  7 name -> (any)
```

As `held`, except that an unbound name isn't a fault: it returns a closure over the current environment that looks the name up when called. Used to pass a parameter on as an argument.

### place

```
10  place  name -> (pointer)
```

Returns a pointer to a `let` variable's cell. Faults if the name is an ordinary parameter, since those are immutable.

### closure

```
11  closure  length:varint [body] -> (closure)
```

Creates a closure over the current environment. The body isn't executed. `length` is its size in bytes.

### block

```
12  block  count:varint [statement*] -> (any)
```

Executes statements in order. All but the last are asserted. The last is executed in `mode`, and its value is returned. In retract mode, faults unless count is 1.

### block (with let)

```
13  block  count:varint [statement*] -> (any)
```

The same, where at least one statement is a `let`. Each `let` extends the environment of the statements after it. `ca list` prints this as `block` too.

### let

```
14  let  name [initial] -> (nothing)
```

Evaluates the operand, stores the value in a new cell, and binds the name to it for the rest of the block. When the block exits, the cell is freed, unless a closure or template that has escaped still refers to it. Valid only directly inside opcode 13.

### list

```
15  list  count:varint [item*] -> (list)
```

Evaluates the operands in order and returns them as a list.

### using

```
16  using  count:varint name* [body] -> (any)
```

Executes the body with the given names bound to the values last stored for them by `bind-name`. This is how a name introduced in a condition, as in `someone (called thief)`, is visible in the code that follows it.

### deferred

```
17  deferred  count:varint name* [body] -> (any)
```

Executes the body. If the result is a closure, returns a copy of it that will bind the names as `using` does, at the time it is called.

### call

```
18  call  def:varint argc:varint [argument*] -> (any)
```

Evaluates the arguments in order, then calls definition `def` with them as its parameters, in `mode`. See 7.5. An argument the callee takes as code is compiled as `closure` or `passed`, and so arrives unevaluated.

### undecided

```
19  undecided
```

Always faults. A placeholder for ambiguous source, which never occurs in a valid story file.

### again

```
20  again  [x] -> (any)
```

Evaluates x and forces the result: `force(evaluate(x), mode)`. Generated by the inliner, where a parameter bound to an expression that may return a closure has been replaced by that expression.

### once

```
21  once  [x] -> (any)
```

Executes x in `mode`. An enclosing lazy host call won't force the result (7.4). Generated by the inliner.

### later

```
22  later  [x] -> (any)
```

`again` with the forcing delayed. As an operand of a `call`, `list` or strict host call, x is evaluated in its turn, but the result is forced only after every operand has been evaluated. This preserves the order that evaluation had before inlining. Anywhere else it is identical to `again`.

## 12. Host calls

In source, a host call is written `@name(operand, operand)`. An entry looks like this:

```
66  poke  pointer value  [writes]
```

* `?` marks an optional operand, and `...` a repeated one.
* `->` gives the type of the result. If there is none, the result is nothing.
* `[lazy]`: operands are executed as the entry describes, and not beforehand. See 7.4.
* `[writes]`: modifies the state, so faults during parsing. See 8.4.
* `[eval only]`: faults in assert mode.
* `[retract]`: permitted in retract mode.

Operand conventions:

* `text` accepts any value, and renders it.
* `list` accepts nothing, as an empty list.
* `code`, `test` and `body` are closures, called by the instruction.
* Any other mismatch of type, or a missing operand, faults.

In the examples, `{ ... }` is a closure and `[a, b]` is a list.

### 12.1 Constants, text and construction

### nothing, true, false

```
32  nothing -> (nothing)
33  true -> (bool)
34  false -> (bool)
```

Source forms only. The assembler emits opcodes 0, 2 and 1 for them.

### parse-number

```
35  parse-number  text -> (number)
```

Parses a decimal integer, ignoring surrounding whitespace. Faults if it isn't one, or doesn't fit in 64 bits.

### template

```
36  template  parts:list -> (template)
```

Constructs a template. Parts are usually texts and closures. Nothing is rendered yet: `"You have [gold] coins."` compiles to a template of a text, a closure and a text.

### char-from-code

```
37  char-from-code  number -> (text)
```

Returns the Unicode character with that code point. Faults if there is none.

### render

```
38  render  value -> (text)
```

Converts a value to text. See 4.4.

### concat-text

```
39  concat-text  value... -> (text)
```

Renders each operand and concatenates the results.

### list

```
40  list  value... -> (list)
```

Returns a list of the operands.

### current-tokens

```
41  current-tokens -> (stream)
```

Returns the stream now being executed. The library stores it in order to repeat a command.

### 12.2 Arithmetic and comparison

### add, subtract, multiply

```
42  add  a:number b:number -> (number)
43  subtract  a:number b:number -> (number)
44  multiply  a:number b:number -> (number)
```

Signed 64-bit arithmetic. Fault on overflow.

### divide

```
45  divide  a:number b:number -> (number)
```

Signed integer division, truncating towards zero: -7 / 2 = -3. Faults if b is zero.

### remainder

```
46  remainder  a:number b:number -> (number)
```

Remainder of that division, with the sign of a: -7 % 2 = -1. Faults if b is zero.

### less

```
47  less  a:number b:number -> (bool)  [eval only]
```

Returns a < b. The other orderings are made from this and `not`.

### equal

```
48  equal  a b -> (bool)  [eval only]
```

Tests equality. See 4.3.

### not

```
49  not  x -> (bool)  [lazy]
```

* evaluate: logical negation of x.
* assert: retracts x.
* retract: asserts x.

### type

```
50  type  value -> (text)
```

Returns the name of the value's type, as listed in 4.1.

### 12.3 Control flow

### if

```
51  if  test then else? -> (any)  [lazy]
```

Evaluates `test`, then executes `then` or `else` in the current mode and returns its value. Returns nothing if the test is false and there is no `else`.

### while

```
52  while  test body  [lazy]
```

Repeats: evaluates `test`, stops if it is false, asserts `body`.

### run

```
53  run  x -> (any)  [lazy]
```

Executes x in the current mode, forcing the result.

### catch-stop

```
54  catch-stop  body -> (bool)  [lazy]
```

Asserts `body`. Returns true if it completes, or false if it was ended by `stop`. Faults and requests aren't caught.

### stop

```
55  stop
```

Unwinds to the innermost `catch-stop`. If there is none, ends the turn.

### panic

```
56  panic  message:text
```

Raises a fault with this message.

### and

```
57  and  a b -> (any)  [lazy]
```

* evaluate: short-circuit conjunction. Returns false if a is false, otherwise the value of b.
* assert: asserts a, then b.
* retract: faults, since it isn't determined which should become false.

### or

```
58  or  a b -> (any)  [lazy] [eval only]
```

Short-circuit disjunction. Returns true if a is true, otherwise the value of b. Faults when asserted or retracted, since it isn't determined which is meant.

### fact

```
59  fact  test make? unmake? -> (any)  [lazy]
```

Defines what an expression does in each mode.

* evaluate: evaluates `test` and returns the value.
* assert: asserts `make`.
* retract: asserts `unmake`.

Faults if the operand for the mode is missing. For example, `x is locked`, for a property `locked`, is in effect:

```
fact(
  peek(property-address(x, locked)),
  poke(property-address(x, locked), true),
  poke(property-address(x, locked), false))
```

### deed

```
60  deed  test perform? unmake? -> (any)  [lazy]
```

Executes identically to `fact`. It marks an action, which has an effect each time it is asserted, where a `fact` establishes a state. The compiler tells them apart.

### tell

```
61  tell  x -> (any)  [lazy]
```

Asserts x, whatever the current mode.

### 12.4 Pointers

### address-of

```
62  address-of  x -> (pointer)  [lazy]
```

Returns a pointer to the storage that x denotes, without reading it. x must be an lvalue:

* a global variable or a `let` variable
* `peek(p)`, which gives p
* a parameter bound to a closure or pointer: resolved through it
* a call to a definition whose body is an lvalue

Faults for anything else. `address-of(peek(property-address(lamp, weight)))` is a pointer to the lamp's weight.

### variable-address

```
63  variable-address  v:variable -> (pointer)
```

Converts a variable ID to a pointer to that variable. For productions with a parameter of kind `variable`, whose value is the ID and not the contents. Also accepts a pointer to a cell, and returns it unchanged.

### property-address

```
64  property-address  object:thing key:property -> (pointer)
```

Returns a pointer to a property of an object. `key` can also be a thing (5.3). `object` can be nothing if the property has an inverse; reading that gives nothing or an empty list.

### peek

```
65  peek  pointer -> (any)  [retract]
```

Loads the value at the pointer. For a property, performs property lookup (5.1), including inheritance. Closures are forced in the current mode.

### poke

```
66  poke  pointer value  [writes]
```

Stores the value at the pointer. A closure, or a parameter bound to one, is stored as a closure and not called. Triggers watches.

### 12.5 Lists

Indices start at 1. Except for the first four, these return new values and don't modify their operands.

### append, prepend

```
67  append  pointer value  [writes]
68  prepend  pointer value  [writes]
```

Add the value to the end or the front of the list at the pointer. O(1), plus a copy if the list is shared, for example with an undo snapshot.

### pop-first

```
69  pop-first  pointer -> (any)  [writes]
```

Removes the first item of the list at the pointer, and returns it, forced. O(1), as above. Faults if the list is empty.

### remove

```
70  remove  pointer value  [writes]
```

Removes the first item equal to the value from the list at the pointer. Does nothing if there is none. O(n).

### flatten

```
71  flatten  lists:list -> (list)
```

Concatenates a list of lists. One level only. Items that are nothing are skipped, and any other non-list faults.

### map

```
72  map  items:list name? body -> (list)  [retract]
```

Calls `body` for each item, in the current mode, and returns a list of the results. The item is bound to the parameter `name`, or to `it` if no name is given. `for each` compiles to this.

`map([1, 2, 3], { it * 2 })` returns `[2, 4, 6]`.

### filter

```
73  filter  items:list name? test -> (list)
```

Returns the items for which `test` is true. The item is bound as in `map`.

### concat-lists

```
74  concat-lists  list... -> (list)
```

Concatenates its operands.

### count

```
75  count  items:list -> (number)
```

Returns the length.

### nth

```
76  nth  items:list index:number -> (any)
```

Returns the item at an index, or nothing if it is out of range.

### contains

```
77  contains  items:list value -> (bool)  [eval only]
```

Tests whether any item equals the value. O(n).

### slice-from

```
78  slice-from  items:list index:number -> (list)
```

Returns the items from an index to the end. An index below 1 is taken as 1.

### range

```
79  range  low:number high:number -> (list)
```

Returns the integers from low to high, inclusive. Empty if high < low. Faults above 1,000,000 items.

### without

```
80  without  items:list value -> (list)
```

Returns a copy without the first item equal to the value.

### shuffle

```
81  shuffle  items:list -> (list)  [writes]
```

Returns a random permutation (Fisher-Yates). It writes only the random number generator's state.

### sort

```
82  sort  items:list keys:list? -> (list)
```

Stable ascending sort. If `keys` is given, it must be the same length, and item i is sorted by key i. Keys must be all numbers or all texts. Texts are compared without regard to case.

`sort(["pear", "fig"], [2, 1])` returns `["fig", "pear"]`.

### reverse

```
83  reverse  items:list -> (list)
```

Returns the items in reverse order.

### 12.6 English

Exact behaviour is defined by `english.rs`.

### indefinite

```
84  indefinite  noun:text -> (text)
```

Prefixes `a` or `an`: "apple" gives "an apple".

### english-list

```
85  english-list  items:list conjunction:text? -> (text)
```

Renders the items as "a, b, and c". The conjunction is "and" by default.

### possessive

```
86  possessive  name:text plural:bool -> (text)
```

Appends `'s`, or `'` if `plural` is true and the name ends in s: "guard" gives "guard's", and plural "guards" gives "guards'".

### singular-verb, plural-verb

```
87  singular-verb  verb:text -> (text)
88  plural-verb  verb:text -> (text)
```

Convert between third person singular and plural: "take" to "takes", and "takes" to "take".

### mention

```
89  mention  object
```

Moves the object to the end of `mentioned`, from which pronouns are resolved. Does nothing during parsing, or if the operand isn't a thing.

### mentioned

```
90  mentioned -> (list)
```

Returns the recently mentioned objects, latest first.

### only-asking

```
91  only-asking -> (bool)
```

Returns true if writes are forbidden at present (8.4). Library code uses it to skip updating internal state, such as which `[one of]` text comes next.

### 12.7 Declarations and objects

### declare-variable

```
92  declare-variable  name:text initial  [writes]
```

Creates a global variable. Does nothing if it already exists. Faults if the name belongs to an object or property.

### declare-property

```
93  declare-property  name:text -> (property)  [writes]
```

Creates a property, or finds the existing one, and returns it. Faults if the name belongs to something else.

### declare-object

```
94  declare-object  name:text -> (thing)  [writes]
```

Creates an object, or finds the existing one, and returns it. A leading article is removed. If there was none, the object is marked `proper`. Returns nothing if the name belongs to a variable, and faults if it belongs to a property.

### declare-if-set

```
95  declare-if-set  name:text  [writes]
```

Compiler use only. Proposes a global variable. It is created at the end of the declaration pass if the name is still unused and the statement parses as an assignment to it. Implements `gold is 5` at the top level.

### declare-verb

```
96  declare-verb  name:text -> (thing)  [writes]
```

`declare-object`, and also registers the object in `verbs` under that name, so that the parser recognises it as an action or event.

### declare-inverse

```
97  declare-inverse  list:property one:property  [writes]
```

Makes `list` the inverse of `one` (5.2). Faults if any object already has either property, or if either already has a different inverse.

### instantiate

```
98  instantiate  class:thing -> (thing)  [writes]
```

Creates an object whose class is `class`, with the same name, and returns it.

### set-class

```
99  set-class  object:thing class:thing -> (thing)  [writes]
```

Sets the object's class, and returns the object. Faults if this would create a cycle.

### is-instance

```
100  is-instance  object class -> (bool)  [eval only]
```

Returns true if `object` is `class`, or inherits from it directly or indirectly. False if either operand isn't a thing.

### instances

```
101  instances  class:thing -> (list)
```

Returns every object that inherits from `class`, directly or indirectly, except `class` itself. Subclasses are included, since they are objects.

### it, set-it

```
102  it -> (any)
103  set-it  object:thing -> (thing)  [writes]
```

Read and write the `it` register (5.4). `set-it` returns its operand.

### name

```
104  name  object:thing -> (text)
```

Returns the object's display name, without an article.

### proper

```
105  proper  object:thing -> (bool)
```

Returns whether the object has a proper name.

### rename

```
106  rename  object:thing name:text proper:bool?  [writes]
```

Sets the display name, and the `proper` flag if given. The identifier used in source is unaffected.

### alias

```
107  alias  object:thing name:text  [writes]
```

Adds a name by which the player can refer to the object.

### random

```
108  random  low:number high:number -> (number)  [writes]
```

Returns a uniformly distributed integer from low to high, inclusive. Faults if high < low.

### 12.8 Parsing

### match

```
109  match  nonterminal:text pattern:text body  [writes]
```

Adds a production at run time, at precedence level `statement`. Parameters in the pattern are in square brackets. `match("command", "hug [x: visible]", { ... })` adds a command.

### use

```
110  use  file:text  [writes]
```

Compiles and runs a source file. Does nothing if identical source has been loaded before.

### tokenize

```
111  tokenize  text -> (stream)
```

Converts text to a stream, translating `#name` to a metacharacter as in source code. Typed input isn't given this treatment, so executing a tokenised input line gives the player access to whatever `root` allows source to do.

### execute

```
112  execute  stream -> (any)
```

Parses the stream with `root` as the start symbol, and asserts the result.

### retry

```
113  retry  report:list answer -> (any)
```

Takes a parse failure report (8.5), replaces tokens 5 to 6 of its stream with one token representing `answer`, and executes the result. After "Which do you mean?", this reruns the command with the chosen object.

### split-command

```
114  split-command  command:closure -> (list)
```

Splits a parsed command that has several objects in one parameter, as `take lamp and coin` does. Returns a list of pairs `[object, closure]`, where the closure performs the command on that object alone. Returns nothing if there was only one object. For `all`, objects used elsewhere in the command are left out.

### 12.9 Conditions and rules

### with-it

```
115  with-it  value code -> (any)  [retract]
```

Calls `code` with `it` set to the value, in the current mode, then restores `it`.

`with-it(4, { it + 1 })` returns 5.

### bind-name

```
116  bind-name  name:text -> (bool)
```

Stores the current value of `it` under a name, for the `using` opcode to bind. Always returns true, so it can be placed in a condition without affecting the result. `someone (called thief)` compiles to a test that `it` is a person, joined by `and` to `bind-name("thief")`.

### find

```
117  find  items:list test -> (any)  [eval only]
```

Returns the first item for which `test` is true, with `it` set to the item. Returns nothing if there is none.

`find([1, 5, 9], { it > 3 })` returns 5.

### find-triggers

```
118  find-triggers  test:closure variable:pointer -> (list)
```

Static analysis: finds which values of a variable could make a condition true, without calling it. The condition is inlined as in 7.8 and searched for comparisons of the variable with a constant. Returns a list of pairs `[value, tag]`, one for each alternative.

* `value` is what the variable must equal, or nothing if it isn't constrained.
* `tag` is the operand of a `trigger-tag` in that alternative, or nothing.

```
{ x is 1 or x is 2 }                       [[1, nothing], [2, nothing]]
{ x is 1 and trigger-tag("late") }         [[1, "late"]]
{ y > 5 }                                  [[nothing, nothing]]
```

An empty list means the condition can never be true. The library uses this to index each rule by the actions that could trigger it, so that only those rules are tested.

### find-past-triggers

```
119  find-past-triggers  test:closure variable:pointer -> (list)
```

The same analysis inside a condition's `search-history` calls, for those that search the whole history of completed actions. Returns the values the variable is compared with there.

### trigger-tag

```
120  trigger-tag  tag -> (bool)
```

Returns true. Its only purpose is to be found by `find-triggers`.

### run-rules

```
121  run-rules  rules:list general-first:bool -> (bool)
```

Runs a rulebook. Each rule is a list `[test, body, instead]`: two closures and a bool.

1. Evaluate every test. Discard the rules whose test is false.
2. Sort the rest from most to least specific: A precedes B if A's test implies B's (7.8). Otherwise their order in the list is kept, and the library puts the newest first.
3. If a rule has `instead` set, discard every rule after it.
4. Assert the bodies in that order, or in reverse if `general-first` is true.

Returns whether a rule with `instead` applied. No test is evaluated after a body has run.

For example, with x = 1 and y = 1, and two rules:

```
A = [{ x > 0 },             { say "general" },  false]
B = [{ x > 0 and y > 0 },   { say "specific" }, false]

run-rules([A, B], false)    says "specific", then "general"
run-rules([A, B], true)     says "general", then "specific"
```

If B had `instead` set, only "specific" would be said, and the result would be true.

### watch

```
122  watch  test body  [writes]
```

Registers a watch (7.7): `body` is asserted each time `test` changes from false to true.

After `watch({ x > 5 }, { say "Over." })`, setting x to 6, 7, 1 and 8 says "Over." twice, at 6 and at 8.

### watch-each

```
123  watch-each  test body  [writes]
```

Registers a watch that is evaluated separately for every object, with `it` set to the object in both `test` and `body`.

### begin-watching

```
124  begin-watching  [writes]
```

Activates watches and memories. Until this is executed, writes don't trigger them. The library calls it once the story has been initialised.

### 12.10 History

### turn

```
125  turn -> (number)
```

Returns the turn counter.

### record-action

```
126  record-action  succeeded:bool action:list  [writes]
```

Adds an entry to the action history, or updates the entry with an equal list. Stores the current turn as the last attempt and, if `succeeded` is true, as the last success. The library's lists are `[action, actor, object, second object]`.

### search-history

```
127  search-history  which:text since:number variables:list test -> (bool)  [eval only]
```

Tests whether any past action satisfies a condition. `variables` is a list of pointers to global variables, one for each element of the recorded lists. For each entry whose last success was on turn `since` or after:

1. Store the entry's elements in the variables.
2. Evaluate `test`.
3. Restore the variables.

Returns true at the first success. If `which` is "tried", the last attempt is used in place of the last success. An action equal to the variables' current values is tested first, then the rest from the latest.

### just-happened

```
128  just-happened  test:closure -> (bool)  [eval only]
```

Evaluates `test`. Returns true if it is true and a `search-history` inside it was satisfied by the current action, the one the variables hold now. Distinguishes "the player has just taken the crown" from "took it at some time".

### was-true-since

```
129  was-true-since  object:thing memory:number turn:number -> (bool)  [eval only]
```

Returns true if a memory's condition (7.7) is true of the object now, or was at any time since that turn. `memory` is an index assigned by the compiler. Implements `the lamp was lit`.

### past-of

```
130  past-of  action:thing participle:text  [writes]
```

Registers an irregular past participle for an action, so that `has shewn` parses as `showing`.

### 12.11 Output and host requests

### print-line

```
131  print-line  value
```

Renders the value to the output, followed by a newline.

### print

```
132  print  value
```

Renders the value to the output.

### end-line

```
133  end-line
```

Outputs a newline, unless the output is empty or already ends with one.

### begin-turn

```
134  begin-turn
```

Increments the turn counter, and marks the current line as a turn for undo. Permitted during parsing.

### fix-random-seed

```
135  fix-random-seed  [writes]
```

Sets `fixed_dice`, so that play always starts with seed 1. For testing.

### undo, restart, quit, save, restore

```
136  undo  [writes]
137  restart  [writes]
138  quit  [writes]
139  save  [writes]
140  restore  [writes]
```

End the turn, and request that operation from the host (section 9). Code after them isn't executed.

### input

```
141  input -> (text)  [writes]
```

Passes any pending output to the host, blocks until the host supplies a line, and returns it with surrounding whitespace removed. The line isn't parsed. Execution then continues within the same turn, so undo returns to before the whole turn. If there is no more input, requests `quit`. Faults if the host doesn't support it, as during compilation.
