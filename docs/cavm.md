# The CalmAdventure Virtual Machine

What the CAVM is and exactly how it behaves: its model, its numbers, how it compares with other machines for interactive fiction, its file format, and every opcode. `design.md` describes the language; this is what the language is compiled to.

This describes format 14. The source is the authority where the two disagree, and each part says which file it is in. `tests/spec.rs` checks that the opcode numbers and the format number here are the real ones.

1. Overview
2. Statistics
3. Comparison with other machines
4. Values
5. The world
6. Code
7. Running
8. Streams and matching
9. Turns, undo and saving
10. Story files
11. Core opcodes
12. Host calls

## 1. Overview

The CAVM runs one kind of thing: a **world**. A world holds the story's things, variables, patterns and code. The compiler leaves one behind, a story file is one written down, a saved game is another, and undo goes back to an earlier one.

Everything that happens is the same loop:

1. Take a **stream**, a list of symbols. What the player types is one.
2. Match it against the group of patterns called `root`.
3. Run the code of the pattern that matched.

Four things about it are unusual:

* **Code is a tree.** An instruction is followed directly by the instructions for its operands. There is no operand stack, there are no registers, and there are no jumps.
* **Code runs in a mode.** The same instruction can ask whether something is so, make it so, or make it not so.
* **Parsing is part of the machine.** The matcher that reads the player's commands is the one that reads source, and the compiler is the same VM.
* **Conditions can be examined.** The machine can work out whether one condition implies another, and what could make one true. Rules depend on this.

It has no addressable memory. A story can't see bytes, and values are only made by instructions.

## 2. Statistics

### Size of the machine

| What | How many |
| --- | --- |
| Core opcodes | 23, numbered 0 to 22 |
| Host calls | 109, numbered 32 to 140 |
| Opcodes in all | 132 |
| Free numbers | 9 for core opcodes, 115 for host calls |
| Types of value | 12, counting nothing |
| Modes | 3 |
| Source | about 8,900 lines of Rust, compiler and player included |
| `ca.exe` | 3.2 MB, with the standard library in it |

### Limits

| What | Limit |
| --- | --- |
| Numbers | 64 bits, signed. Overflow is a fault, and never wraps |
| Things | about 4 billion by number, though only the first 3 billion or so can be used as property keys |
| Properties | about 1 billion (2^30) |
| Calls inside calls | 4,000, then a fault |
| `@range` | 1,000,000 numbers |
| Undo | 200 turns, kept by the player program and not the VM |
| Things remembered as mentioned | 64 |
| Words in a name | 8 |
| Unfolding a condition | 60 deep, after which that part counts as unknown |
| Text, lists, code | no fixed limit but memory |

The interpreter runs on a thread with 1 GB of stack reserved, since both matching and running recurse.

### Story files

Built with `--release`:

| Story | Source lines | File | Uncompressed | Code | Instructions | Definitions kept |
| --- | --- | --- | --- | --- | --- | --- |
| `guess.cas`, no library | 40 | 481 B | 2.8 KB | 155 B | 76 | 8 of 157 |
| `bedroom.cas` | 13 | 6.2 KB | 32.6 KB | 10.2 KB | 4,582 | 118 of 568 |
| `house.cas` | 70 | 7.0 KB | 34.6 KB | 11.2 KB | 5,038 | 123 of 571 |
| `blackjack.cas` | 98 | 7.9 KB | 36.8 KB | 11.6 KB | 5,227 | 192 of 577 |
| 100 rooms, 576 things | 1,504 | 10 KB | | | | |

So the standard library costs about 6 KB, and a story adds little to that. The 100 rooms are very alike, which flatters the compression; a story with a lot of prose will be bigger. A saved game holds the whole world, code included, so it is about the size of its story: 7.5 KB for `house.cas`.

### Instructions

With the library, an instruction takes 2.2 bytes on average, operand numbers included. The deepest nesting in one piece of code is 15. About 60% are core opcodes and the rest host calls. In `house.cas` the commonest are:

| Instruction | Share |
| --- | --- |
| `variable` | 9.5% |
| `value` | 8.3% |
| `thing` | 7.4% |
| `hole` | 6.6% |
| `@fact` | 5.5% |
| `call` | 5.3% |
| `once` | 4.2% |
| `later` | 4.0% |
| `@equal` | 3.6% |
| `closure` | 3.5% |

It uses 83 of the 132 opcodes.

### Speed

Measured on one Windows PC in December 2026, so treat these as proportions.

| What | Time |
| --- | --- |
| Adding one to a variable in a loop, about 10 instructions | 225 ns |
| The same through a call | 300 ns |
| The same, adding to the end of a list too | 337 ns |
| One call of a recursive `fib` | 253 ns |

| In play | 1 room, 48 things | 100 rooms, 576 things |
| --- | --- | --- |
| Reading the story file | 0.55 ms | 1.23 ms |
| `look` | 0.043 ms | 0.044 ms |
| `take lamp0` | 0.050 ms | 0.240 ms |
| `north` | 0.031 ms | 0.064 ms |
| A command that isn't understood | 0.017 ms | 0.023 ms |
| A snapshot for undo | 0.001 ms | 0.001 ms |
| Compiling | 288 ms | 856 ms |

An instruction takes about 20 ns. `take` grows here because each room of this test has its own rules for taking, and every one has its condition asked.

To measure again:

```
cargo run --release --example census -- games/house.cas
cargo run --release --example bench -- 1 100
```

## 3. Comparison with other machines

The facts about the others come from their own specifications, linked at the end of this section. I haven't timed them against the CAVM, so nothing here says how much faster they are.

| | CAVM | Z-machine | Glulx | T3 (TADS 3) | Å-machine (Dialog) |
| --- | --- | --- | --- | --- | --- |
| Kind | tree | stack and variables | stack and memory | stack | registers and unification |
| Word | typed values, 64-bit numbers | 16 bits | 32 bits | typed values, 32-bit numbers | 16 bits, tagged |
| Opcodes | 132 | 121 over all versions | 150 | 157 | not counted |
| Addressable memory | none | yes | yes | no, objects and pools | an area for objects and variables |
| Largest story | no fixed limit | 128, 256 or 512 KB by version | 4 GB | 32-bit offsets | not checked |
| Memory management | reference counts | by the story | by the story, with a heap to ask for | garbage collected | heaps wound back on failure |
| Player's commands | the machine's matcher | split into dictionary words; the story does the rest | by the story | by the story | split into words; the story does the rest |
| Undo | an earlier world | a saved copy of the state | a saved copy of the state | a log of changes | a saved copy of the state |
| Output | text | text, windows, styles, sound | through Glk | by intrinsic functions | text, with styles |
| Implementations | one | many | several | few | several |

### The Z-machine

The Z-machine is a small computer. It has bytes at addresses, a program counter and a stack of 16-bit words, and its instructions are the kind any processor has: add, load, jump if equal. It knows a little about interactive fiction, chiefly a tree of objects with attributes and properties, and a dictionary. Grammar, rules and the world model are compiled into the story.

The CAVM puts the line much higher. `@run-rules` and `@search-history` are single instructions, and matching a command isn't an instruction at all. That makes stories small and the machine large. A Z-machine interpreter is a reasonable project for one person working from the standard. A second CAVM would have to reproduce the matcher, the comparison of conditions and the English word forms, and there isn't one.

The object trees differ too. The Z-machine's is built in, where the CAVM has only properties, of which a pair can be each other's inverse. `location` and `contents` are such a pair, made by a line of the library.

### Glulx

Glulx is the Z-machine's idea without the 16-bit limits, with input and output handed to Glk. It is the most like an ordinary processor of any here, so it is a good target for a compiler, and other languages have been compiled to it. Nobody could sensibly do that with the CAVM, which has nothing resembling memory.

It also numbers its versions so that old stories keep working, and has a way to ask an interpreter what it supports. The CAVM refuses any file of another format. That suits a language that changes every week, and will have to change before stories are meant to last.

### T3

T3 is the closest in spirit: typed values, objects and lists that look after themselves, closures, and undo as a service of the machine. It is a stack machine with a conventional instruction set, and what its library does with rules and parsing is ordinary code.

Its undo is a log of what changed since each savepoint. The CAVM keeps whole earlier worlds instead, which cost little because each shares with the next everything a turn didn't touch. The first change to a shared list or thing in a turn copies it.

### The Å-machine

The Å-machine also builds a language's central idea into its instructions: unification and choice points, for Dialog's way of trying one thing after another. The CAVM's equivalents are its modes and its matcher. The Å-machine is made to be small enough for a Commodore 64, and the CAVM isn't.

### What the design costs

* **Speed per instruction.** Each one is reached by a recursive call, and what a hole holds is found by comparing names. A turn is still far below what anyone could notice, because so much happens in each instruction. Long calculations in a story will be slow.
* **Saving only between turns.** A world has no program counter or stack in it, so there is nothing to say where in the middle of some code the story had got to. `@save` ends the turn that asks for it.
* **Portability.** The file format is a Rust program's data written down, and some behaviour is only defined by that program.

### What it buys

* Undo, saving, restarting and story files are one mechanism.
* A story can be listed back as readable code, with `ca list`.
* The compiler can check that nothing is asked that only does something, or the other way round.
* A fault stops one turn and never the program, since there is no memory to corrupt.

Sources: [Z-Machine Standards Document 1.1](https://inform-fiction.org/zmachine/standards/current/index.html), [Glulx specification](https://eblong.com/zarf/glulx/Glulx-Spec.html), [T3 VM technical documentation](https://www.tads.org/t3doc/doc/techman/t3spec.htm), [Å-machine specification 0.3](https://www.linusakesson.net/dialog/aamachine/aam-specification-0.3.txt), which is not the latest.

## 4. Values

In `world.rs`. Values have types, and the places that hold them don't.

| Type | What it is |
| --- | --- |
| nothing | No value |
| bool | True or false |
| number | A 64-bit signed integer |
| text | Unicode text |
| template | A list of parts, each a text or something to render. It can also carry the thing it was read from, which is `it` while it is rendered |
| closure | Code and the frame it was made in |
| thing | The number of an object |
| property | The number of a property |
| variable | The number of a variable, and not what is in it |
| pointer | A place: a variable, a thing's property, or a cell |
| list | Any values, in order |
| stream | A list of symbols |

Lists and texts are values: changing a list in one place changes no other.

**Truth.** Nothing, false, 0, an empty text and an empty list are false. Everything else is true, including an empty template: `if ""` is true, since `""` in source is a template that hasn't been rendered.

**Equality.** Two texts or templates are equal if they render to the same text. Otherwise two values are equal if they have the same type and contents. The items of two lists are compared as they are and not rendered, so there a text never equals a template. Closures are equal if their code and frames are.

**Rendering** turns a value into text, by these rules:

* nothing: no text
* a bool: `true` or `false`
* a number: its digits
* a thing or property: its name. A thing used as a property is `exit`
* a variable or pointer: what it holds, rendered
* a closure: its answer when run, rendered
* a list: its items, as `a, b, and c`
* a template: each part rendered and joined. When it is being said and not only rendered, a part that isn't a fixed text and starts a sentence is given a capital

## 5. The world

In `world.rs`. These are its fields, in the order they are written to a file.

| Field | What it holds |
| --- | --- |
| `metas` | What each symbol below zero stands for: a name, or a value |
| `defs` | Definitions: patterns and routines, with their code |
| `groups` | For each group of patterns, the numbers of its definitions |
| `scopes` | For each scope, the definition that lists its things |
| `levels` | Precedence levels the story added |
| `names` | What each global name is: a thing, a variable or a property |
| `objects` | Things |
| `variables` | The value of each variable |
| `cells` | The values of names made by `let` |
| `properties` | The name of each property |
| `inverses` | Pairs of properties: one that holds a thing, and the list of what holds each thing in it |
| `it` | What `it` is now |
| `mentioned` | Things that have been named, the latest last |
| `random` | The state of the dice |
| `seen` | Hashes of the source files read |
| `story` | A hash of all the source, which says which story this is |
| `fixed_dice` | Whether to play with the same dice each time |
| `verbs` | Actions and events by their names |
| `turn` | The number of turns begun |
| `deeds` | What has been done, with the turns it was last tried and last worked |
| `memories` | Conditions whose past is followed |
| `remembered` | For each memory and thing, the last turn it was true, once it has stopped being so |
| `watches` | Conditions with something to run when they become true |
| `watching` | Whether play has begun, as far as watches go |

**A thing** has a name, whether that is a proper name, other names, a class, and its own properties. A class is a thing that others name as theirs.

**Reading a property** looks at the thing, then its class, then that one's class. If nothing has it, it is nothing. If a closure is found, it is run with `it` as the thing that was asked, whichever class it came from. A template found is given that thing to keep as its `it`.

**Inverses.** A property in a pair isn't inherited. Setting the one that holds a thing takes this thing out of the old holder's list and puts it in the new one's: at the front in play, and in order of number before play begins. The list can't be set. The same properties of nothing can be read, and give nothing and an empty list.

**A thing as a property.** Property numbers from 2^30 up are things: number 2^30 + n is thing n. The exits of a room are kept under directions this way.

**Random numbers** are splitmix64. With `random` as a wrapping 64-bit number:

```
random += 0x9e3779b97f4a7c15
z = random
z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9
z = (z ^ (z >> 27)) * 0x94d049bb133111eb
z = z ^ (z >> 31)
result = low + ((z as u128 * (high - low + 1)) >> 64)
```

## 6. Code

In `code.rs`. Code is kept in **chunks**, one for each definition, and one for some closures made while compiling. A chunk is its bytes, a table of names, and a table of values.

An instruction is:

1. A byte: the opcode.
2. Its numbers, if it has any.
3. The instructions for its operands, one after another.

Nothing says how long an operand is, except where the machine has to pass over one without running it. In that case its length in bytes comes just before it.

**Numbers** are written seven bits to a byte, the lowest first, with the top bit set on every byte but the last. The operand of `number` is signed, as `(n << 1) ^ (n >> 63)`, so 0, -1, 1, -2 are written as 0, 1, 2, 3.

A **name** or **value** operand is an index into the chunk's own tables. Names are of holes, and are only compared for being the same.

There are no jumps and no addresses in code, so any instruction with its operands can be moved or copied whole, within a chunk.

This is `guesses += 1`, where `guesses` is variable 3:

```
 0  42 02        @poke, 2 arguments
 2  3e 01 02       @address-of, 1 argument, which is 2 bytes long
 5  06 03            variable 3
 7  2a 02          @add, 2 arguments
 9  06 03            variable 3
11  03 02            number 1
```

`ca list story.cax` writes out all the code in a story in this way, without the hex.

**Frames.** A frame holds names, a value for each, and the frame outside it. Calling a definition makes one, with its holes as the names. A frame never changes, so closures share them freely. A name is looked for from the innermost frame outwards.

**Cells.** What `let` makes can change, so its frame holds the number of a cell, and the value is in the world. A cell goes when its block ends, unless a closure or template that could ask for it is still held somewhere.

**Closures.** A closure is a chunk, a place in it, a frame, and the names it can use that `@bind-name` gives.

## 7. Running

In `run.rs`.

### Modes

Code runs in one of three modes:

* **Ask**: its answer is wanted.
* **Tell**: make it so, or do it.
* **Untell**: make it not so.

A line of a block is told, and an argument is asked. The last line of a block has the block's own mode. Forms, below, choose the mode of each argument, and that is how telling `x is lit and y is open` reaches both of its parts.

Most instructions behave the same when asked and told. Some can't be told, because they only answer: `@less`, `@equal`, `@contains`, `@is-instance`, `@or`, `@search-history`, `@was-true-since`, `@just-happened` and `@find`. Untelling is rarer still, and the tables below say what allows it. Anything else is a fault. The compiler finds nearly all of these first, in `modes.rs`.

### Running a value

"Run" means one thing throughout: a closure is run, in the current mode, and gives its answer. A cell gives what is in it, run. Any other value is its own answer.

Reading a variable or hole runs what is in it. Reading a property does too, with `it` set.

### Host calls and forms

An ordinary host call asks all its arguments, left to right, and then acts on their values.

A **form** is given its arguments unrun, each with its length before it, and decides which to run and in what mode. The forms are `@if`, `@while`, `@and`, `@or`, `@not`, `@fact`, `@deed`, `@run`, `@tell`, `@catch-stop` and `@address-of`. When a form runs an argument and gets a closure, it runs that too, unless the argument is a `hole`, `again` or `once`, which have already had that done.

Forms ignore arguments after the third. A call with too few is a fault.

### Places

`@address-of` finds the place some code names without reading it. It follows:

* a variable to itself
* a hole to its cell, or to what its closure or pointer names
* a call to what the routine's body names
* `@peek(p)` to the pointer p
* a block of one line, `once`, `using`, `deferred` and `closure` to what is inside

Anything else is a fault: it can be asked, but not changed.

### Definitions

A definition's body is one of:

* **Code**, run with a frame of its holes. A body written in braces is asked for a closure, which is then run in the call's mode.
* **A value** kept from when it was made, such as a closure from `@match`.
* **Versions.** Each is a definition with a test. They are kept in order from the closest: one is closer than another if its test implies the other's, and the newest is first where neither does. When asked or untold, or for a fact, the first whose test is true runs. Otherwise all whose tests are true run, from the general to the closest, except that one saying `instead` leaves out any less close than itself.

### Signals

Running stops early for one of three reasons:

* **Stop**, from `@stop`. The nearest `@catch-stop` catches it, or else the turn ends quietly.
* **A request** to the player program, from `@undo`, `@restart`, `@quit`, `@save` or `@restore`. The turn is over.
* **A fault**, with a message. The turn ends and the message is shown, with the routines it happened in if the story wasn't built with `--release`. What the turn had already changed stays changed.

### Watches

In `watch.rs`. While a watched condition is asked, every variable, property, class and name it looks at is noted. When one of those changes, the condition is asked again. If it has gone from false to true, its body runs at once, in the middle of whatever made the change. All the affected conditions are asked before any body runs.

Memories work the same way. When one goes from true to false, the turn is written down in `remembered`.

The answers aren't in the world. They are worked out again after undo or restore, before the next change.

### Implication

In `logic.rs`. To compare two conditions, each is unfolded: every call is replaced by its body, until there are only host calls, variables and known values. Then `a` implies `b` if any of these is so:

* they are the same, with nothing unknown in them
* `a` is an `or`, and every part implies `b`
* `b` is an `and`, and `a` implies every part
* `a` is known to be false, or `b` to be true
* `b` is an `or`, and `a` implies some part
* `a` is an `and`, and some part implies `b`
* both are `not`, and what `b` denies implies what `a` denies
* `a` says something is of a class, or is equal to a thing, and `b` says it is of a class that includes that
* both are `@search-history` of the same kind and time, and the tests inside imply

Otherwise it doesn't, as far as the machine knows. It doesn't know that `x > 5` implies `x > 3`.

## 8. Streams and matching

In `matcher.rs` and `pattern.rs`.

A **symbol** is a signed 32-bit number. Zero and up are Unicode characters. Below zero, symbol -(n + 1) is entry n of `metas`, which is a name such as `#command-start`, or a value. What the player types only ever becomes characters, so it can't contain a metacharacter.

A **pattern** is a list of elements:

* `Literal`: characters, compared without regard to case
* `Either`: any one of several of those
* `Meta`: one metacharacter
* `Space`: any amount of blank, including none where two words wouldn't run together
* `Hole`: a name and a kind. The kinds are listed in `design.md`

A **reading** of a pattern at a place is where it ends and what code it makes. A group gives, for each place it could end and each level, the reading that is best by these, in order:

1. the most literal characters matched
2. the most things named in full
3. the most guards passed
4. the fewest patterns used

Two that are equal in all four are both kept, as a choice. If one is left when a command has been matched, the player is asked which they meant.

A pattern that begins with a hole of its own group, as `(a) + (b)` does, is grown from the readings already found. Its level decides which it can grow from.

**Matching can't change the world.** Guards, scopes and watched conditions run while something is being worked out, and any host call marked * below is then a fault. The one exception is changing what `let` made.

**When nothing matches,** the machine executes a stream of `#misunderstood` and one value, a list:

1. the reason: `which`, `ambiguous`, `empty`, `verb`, `missing`, `all`, `scope` or `sentence`
2. the scope that had nothing to match, or an empty text
3. the words from where it stopped
4. the things it could have meant
5. where in the stream those words start
6. where they end
7. the stream
8. the whole line as text

`@retry` takes that list and an answer, and puts the answer in place of the words from 5 to 6.

These are the streams the machine executes itself, all against `root`:

| Stream | When |
| --- | --- |
| `#play-start` | Play begins |
| `#command-start` text `#command-end` | The player enters a line |
| `#misunderstood` report | A line couldn't be read |
| `#status` | The status line is wanted. Nothing can change while this runs, and what it prints is the status |

## 9. Turns, undo and saving

In `play.rs`. These belong to the program running the VM.

Before each line, it keeps a copy of the world. If the line called `@begin-turn` and didn't end in a request, the copy goes on the list for undo. So a line that wasn't understood can't be undone, and needn't be. If the turn ended in a fault, it can still be undone.

* **Undo** makes the last world on the list the current one.
* **Restart** goes back to the world in the story file, with a new seed made from the old one, and empties the list.
* **Save** writes the world to a file. The world is as the turn left it when it asked.
* **Restore** reads one. Its `story` must be that of the story being played. The world before goes on the list, so restoring can be undone.

The seed goes in `random` when play begins. A story with `fixed_dice` starts with 1, whatever seed was asked for.

## 10. Story files

In `file.rs` and `pack.rs`. Story files (`.cax`) and saved games have the same format:

1. The bytes `CalmAdventure 14` and a newline. A file with another number is refused.
2. The rest, compressed with Brotli.

Uncompressed, that is three things in [postcard](https://postcard.jamesmunns.com/wire-format) format:

1. **Names**: a list of texts. Everywhere else, a name is its index here.
2. **Chunks**: a list, each as a length and that many bytes. One only refers to those before it. Everywhere else, a chunk is its index here.
3. **The world**: a length and its bytes. Its fields are in the order of section 5.

Postcard writes a struct as its fields in order, with nothing between them. Numbers are as in section 6, and signed ones as `number` is. A bool is one byte. A list or text has its length first. An optional value is a 0, or a 1 and the value. A choice is its index, then its contents. The order of fields and choices is that of the types in `world.rs` and `code.rs`.

The format number goes up whenever any of those types changes, and whenever a host call is added, removed or moved.

**What the packer does.** A story file isn't quite the world the compiler left:

* The code of small definitions is put where they are used. This is what makes `again`, `once` and `later`.
* Definitions that play can't reach are emptied. They keep their numbers.
* Source text is dropped.
* With `--release`, so are the heads and line numbers of definitions, and fixed dice.

A story that could read source while it is played keeps every definition. That means one that uses `@tokenize`, `@match` or `@use`, or has a hole for any phrase.

## 11. Core opcodes

"Operand" here means code that follows. The names are those `ca list` uses, except where it says.

| Number | Name | Numbers | Operands | What it does |
| --- | --- | --- | --- | --- |
| 0 | `nothing` | | | Gives nothing |
| 1 | `false` | | | Gives false |
| 2 | `true` | | | Gives true |
| 3 | `number` | signed number | | Gives the number |
| 4 | `value` | value | | Gives a value from the chunk's table |
| 5 | `thing` | thing | | Gives the thing |
| 6 | `variable` | variable | | Reads the variable, and runs what is in it |
| 7 | `hole` | name | | Finds the hole, and runs what is in it |
| 8 | `held` | 7, name | | Gives what is in the hole, without running it |
| 9 | `passed` | 7, name | | The same, but if there is no such hole yet, gives a closure that will ask for it |
| 10 | `place` | name | | Gives a pointer to what `let` made. A fault for any other hole |
| 11 | `closure` | length | 1 | Makes a closure of the operand and the current frame, and passes over it |
| 12 | `block` | count | that many | Tells each but the last, which is run in the block's mode. Its answer is the block's |
| 13 | `block`, with `let` | count | that many | The same, where some lines are `let` |
| 14 | `let` | name | 1 | Asks the operand, and keeps the answer in a new cell under the name, for the rest of the block |
| 15 | `list` | count | that many | Asks each, and gives a list of the answers |
| 16 | `using` | count, names | 1 | Runs the operand in a frame of what `@bind-name` has given those names |
| 17 | `deferred` | count, names | 1 | Runs the operand. If it gives a closure, that will do as `using` does when it runs |
| 18 | `call` | definition, count | that many | Asks each operand, and runs the definition with the answers in its holes |
| 19 | `undecided` | | | A fault. It stands for source with two meanings, and no story file should have one |
| 20 | `again` | | 1 | Asks the operand, then runs the answer in the current mode |
| 21 | `once` | | 1 | Runs the operand. A form it is given to won't run the answer again |
| 22 | `later` | | 1 | In the arguments of a call, list or ordinary host call: asks the operand, and runs the answer once all the arguments have been asked. Elsewhere it is `again` |

Numbers 23 to 31 are free.

**The byte after 8 and 9** is always 7, the opcode of `hole`. When the machine has to make a closure that asks for the hole, that is where the closure's code starts.

**A cell is never handed over by `held` or `passed`**, only a closure that reads it. That is how the machine knows when a cell is no longer wanted.

**Untold,** 0 to 5 and 15 are faults, and so is a block of more or fewer than one line. The closure and hole instructions that don't run anything ignore the mode.

## 12. Host calls

Each is one opcode, followed by how many arguments it has and then the arguments. In source it is `@name(arguments)`.

* `*` after a name: it changes the world, so it is a fault while matching.
* **form**: it runs its own arguments, each of which has its length before it. See section 7.
* Square brackets: an argument that can be left out.
* Every one that says nothing about its answer gives nothing.
* An argument that should be a list can be nothing, which counts as an empty one.
* An argument that should be text can be any value, and is rendered.
* An argument called `test` or `body` is a closure.

### Values

| Number | Call | What it does |
| --- | --- | --- |
| 32 | `@nothing()` | Gives nothing. Always written as opcode 0 |
| 33 | `@true()` | Gives true. Always written as opcode 2 |
| 34 | `@false()` | Gives false. Always written as opcode 1 |
| 35 | `@parse-number(text)` | The number the text says in digits, ignoring space around it. A fault if it isn't one |
| 36 | `@template(parts)` | A template of a list of parts |
| 37 | `@char-from-code(number)` | The Unicode character with that number, as a text |
| 38 | `@render(value)` | The value as a text |
| 39 | `@concat-text(value, ...)` | All of them rendered, as one text |
| 40 | `@list(value, ...)` | A list of them |
| 41 | `@current-tokens()` | The stream being executed |

### Arithmetic and comparison

| Number | Call | What it does |
| --- | --- | --- |
| 42 | `@add(a, b)` | a + b. A result too big for 64 bits is a fault, here and in the next four |
| 43 | `@subtract(a, b)` | a - b |
| 44 | `@multiply(a, b)` | a * b |
| 45 | `@divide(a, b)` | a / b, rounded towards zero: -7 / 2 is -3. Dividing by zero is a fault |
| 46 | `@remainder(a, b)` | What `@divide` leaves, with the sign of a: -7 mod 2 is -1 |
| 47 | `@less(a, b)` | Whether a < b. Both must be numbers |
| 48 | `@equal(a, b)` | Whether they are equal, as in section 4 |
| 49 | `@not(x)` | Form. Asked, whether x is false. Told, untells x. Untold, tells x |
| 50 | `@type(value)` | The name of its type, as a text |

### Running

| Number | Call | What it does |
| --- | --- | --- |
| 51 | `@if(test, then, [else])` | Form. Asks the test, and runs one of the others in the current mode. With no `else` it gives nothing |
| 52 | `@while(test, body)` | Form. Tells the body for as long as the test is true |
| 53 | `@run(code)` | Form. Runs it in the current mode |
| 54 | `@catch-stop(code)` | Form. Tells it. Gives true if it finished, and false if `@stop` ended it |
| 55 | `@stop()` | Ends everything up to the nearest `@catch-stop` |
| 56 | `@panic(message)` | A fault with that message |
| 57 | `@and(a, b)` | Form. Asked, b's answer if a is true, and otherwise false. Told, tells both. Can't be untold |
| 58 | `@or(a, b)` | Form. Asked, true if a is true, and otherwise b's answer. Can't be told or untold |
| 59 | `@fact(ask, [tell], [untell])` | Form. Asks the first, tells the second when told, and tells the third when untold. A fault if that one is missing |
| 60 | `@deed(ask, [tell], [untell])` | Form. Runs as `@fact` does. The compiler treats it as something that happens each time it is told |
| 61 | `@tell(code)` | Form. Tells it, whatever the mode |

### Places

| Number | Call | What it does |
| --- | --- | --- |
| 62 | `@address-of(code)` | Form. A pointer to the place the code names. See section 7 |
| 63 | `@variable-address(variable)` | A pointer to a variable given as a value, as a hole of the kind `variable` holds |
| 64 | `@property-address(thing, property)` | A pointer to a thing's property. The property can be a thing. The thing can be nothing, for a property with an inverse |
| 65 | `@peek(pointer)` | What is there, run. Can be untold, which untells it |
| 66 | `@poke(pointer, value)` * | Puts a value there. A closure is put there unrun if it comes straight from a hole or `closure` |

### Lists

| Number | Call | What it does |
| --- | --- | --- |
| 67 | `@append(pointer, value)` * | Adds to the end of the list there. The same time however long the list is |
| 68 | `@prepend(pointer, value)` * | Adds to the front, as quickly |
| 69 | `@pop-first(pointer)` * | Takes off the first and gives it, run. A fault if there is none |
| 70 | `@remove(pointer, value)` * | Takes out the first item equal to the value, if there is one |
| 71 | `@flatten(lists)` | A list of lists as one list. Nothing among them is ignored |
| 72 | `@map(items, [name], body)` | Runs the body for each item, in the current mode, and gives a list of the answers. The item is a hole with that name, or `it` if there is no name |
| 73 | `@filter(items, [name], test)` | Those items the test is true of |
| 74 | `@concat-lists(list, ...)` | All of them as one list |
| 75 | `@count(items)` | How many there are |
| 76 | `@nth(items, number)` | An item, counting from 1, or nothing if there isn't one |
| 77 | `@contains(items, value)` | Whether any item is equal to the value |
| 78 | `@slice-from(items, number)` | The items from that one on. Less than 1 counts as 1 |
| 79 | `@range(low, high)` | The numbers from low to high. Empty if high is less |
| 80 | `@without(items, value)` | A list without the first item equal to the value |
| 81 | `@shuffle(items)` * | A list of them in random order. It changes the dice, and not the list it is given |
| 82 | `@sort(items, [keys])` | Them in order, lowest first, by their keys or themselves. Those must be all numbers or all text. Case is ignored, and equal items stay in the order they were |
| 83 | `@reverse(items)` | Them backwards |

The four that take a pointer copy the list first only if something else has it, such as the world kept for undo. If the place is empty or only its class has a list there, they start from what is read there.

### English

In `english.rs`, which defines exactly what these give.

| Number | Call | What it does |
| --- | --- | --- |
| 84 | `@indefinite(text)` | It with `a` or `an` |
| 85 | `@english-list(items, [word])` | Them as `a, b, and c`, or with another word for `and` |
| 86 | `@possessive(name, several)` | It with `'s`, or with `'` if several is true and it ends in s |
| 87 | `@singular-verb(verb)` | `take` as `takes` |
| 88 | `@plural-verb(verb)` | `takes` as `take` |
| 89 | `@mention(thing)` | Notes that it has been named. Does nothing while matching, or for anything but a thing |
| 90 | `@mentioned()` | The things named so far, the latest first |
| 91 | `@only-asking()` | Whether something is being matched or worked out, so that nothing may change |

### Declaring and things

| Number | Call | What it does |
| --- | --- | --- |
| 92 | `@declare-variable(name, value)` * | Makes a variable that starts as the value. Does nothing if there is one, and is a fault if the name is something else |
| 93 | `@declare-property(name)` * | Makes a property if there isn't one, and gives it |
| 94 | `@declare-object(name)` * | Makes a thing if there isn't one, and gives it. An article in the name is taken off, and means it isn't a proper name. Gives nothing if the name is a variable |
| 95 | `@declare-if-set(name)` * | For the compiler: a variable of that name is made after the file's declarations are read, if nothing else has it and the line gives it a value |
| 96 | `@declare-verb(name)` * | As `@declare-object`, and makes it the action or event with that name |
| 97 | `@declare-inverse(list, one)` * | Makes the first property the list of what holds each thing in the second. It must come before any thing has either |
| 98 | `@instantiate(class)` * | Makes a new thing of a class, with the class's name, and gives it |
| 99 | `@set-class(thing, class)` * | Changes a thing's class, and gives the thing. A fault if it would go in a circle |
| 100 | `@is-instance(thing, class)` | Whether it is that thing, or is of that class by any number of steps. False if either isn't a thing |
| 101 | `@instances(class)` | Everything of that class, its subclasses included, but not the class itself |
| 102 | `@it()` | What `it` is |
| 103 | `@set-it(thing)` * | Changes what `it` is, and gives the thing |
| 104 | `@name(thing)` | Its name, without an article |
| 105 | `@proper(thing)` | Whether that is a proper name |
| 106 | `@rename(thing, name, [proper])` * | Changes what it is shown as. The name it has in source stays the same |
| 107 | `@alias(thing, name)` * | Adds another name the player can use |
| 108 | `@random(low, high)` * | A random number from low to high, both included. A fault if high is less |

### Patterns and streams

| Number | Call | What it does |
| --- | --- | --- |
| 109 | `@match(group, pattern, body)` * | Adds a pattern to a group. The pattern is a text with its holes in square brackets, and is at the level `statement` |
| 110 | `@use(file)` * | Reads a source file, unless one with the same words has been read |
| 111 | `@tokenize(text)` | The text as a stream, reading `#name` as a metacharacter. This is what turns a player's words into source |
| 112 | `@execute(stream)` | Matches a stream against `root` and tells the result |
| 113 | `@retry(report, answer)` | Executes the stream of a report again, with the answer in place of the words it stopped at |
| 114 | `@split-command(line)` | For a command given several things: a list, for each, of the thing and a closure that does the command to it alone. Nothing for any other command |

### Conditions

| Number | Call | What it does |
| --- | --- | --- |
| 115 | `@with-it(value, code)` | Runs the code with `it` as the value. Can be told and untold |
| 116 | `@bind-name(name)` | Gives what `it` is now a name, for `using` to pick up. Always true |
| 117 | `@find(items, test)` | The first item the test is true of, as `it`, or nothing |
| 118 | `@find-triggers(test, pointer)` | Each way the test could be true, without running it: a list of what the variable at the pointer would have to be, and the tag of any `@trigger-tag`. Either can be nothing |
| 119 | `@find-past-triggers(test, pointer)` | The values of that variable in what the test says has ever been done |
| 120 | `@trigger-tag(tag)` | True. It is there for `@find-triggers` to find |
| 121 | `@run-rules(rules, general-first)` | Runs those rules whose tests are true, and gives whether one replaced others. Each rule is a list of a test, a body, and whether it is `instead`. They go from the closest to the most general, or the other way if the second argument is true |
| 122 | `@watch(test, body)` * | Runs the body each time the test becomes true |
| 123 | `@watch-each(test, body)` * | The same, asked of every thing as `it` |
| 124 | `@begin-watching()` * | From here on, changes count |

`@run-rules` asks every test before it runs any body. An `instead` rule leaves out all those less close than itself.

### The past

| Number | Call | What it does |
| --- | --- | --- |
| 125 | `@turn()` | The number of turns begun |
| 126 | `@record-action(worked, what)` * | Notes that the list `what` was tried this turn, and whether it worked. The same list again updates the first |
| 127 | `@search-history(which, since, variables, test)` | Whether the test is true of anything done, or tried if `which` is `tried`, since a turn. Each time, the variables at those pointers hold what was noted |
| 128 | `@just-happened(test)` | Whether the test is true, and what is being done now is one of the things it says were done |
| 129 | `@was-true-since(thing, memory, turn)` | Whether a memory is true of the thing, or has been since that turn |
| 130 | `@past-of(action, word)` * | Makes `has` and the word another name of an action |

### Output and the player program

| Number | Call | What it does |
| --- | --- | --- |
| 131 | `@print-line(value)` | Says the value, and ends the line |
| 132 | `@print(value)` | Says the value |
| 133 | `@end-line()` | Ends the line, unless it is already ended or nothing has been said this turn |
| 134 | `@begin-turn()` | Counts a turn, and makes this line one that can be undone |
| 135 | `@fix-random-seed()` * | Has the story played with the same dice each time |
| 136 | `@undo()` * | Asks for the last turn to be undone |
| 137 | `@restart()` * | Asks for the story to begin again |
| 138 | `@quit()` * | Asks for the story to end |
| 139 | `@save()` * | Asks for the world to be saved |
| 140 | `@restore()` * | Asks for a saved world |

Numbers 141 to 255 are free. A new host call can go anywhere in the list in `host.rs`, but every one after it then changes its number, and the format number has to go up.

`@closure(hole)` looks like a host call in source and isn't one. It is read by the matcher, and becomes `held`.
