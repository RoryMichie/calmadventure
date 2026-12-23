# Design

What CalmAdventure is and how it behaves. The syntax built into the VM is `def`, names, and `@host(calls)`; the rest of the language is patterns in `stdlib/`.

## Streams

A stream is a list of integers. Characters are zero and up. Metacharacters are negative, so nothing a player types can be one.

Source writes a metacharacter as `#meta-name`, and reading source converts it. Any name will do; the first use of one gives it a number. `##meta-name` is the name as text. A negative number can also stand for a value, such as a thing already worked out.

## The loop

Everything is: take a stream, match it, run the result. `@execute` does it from inside the language, and a match always begins at the group called `root`. The root patterns in `parser.cai` are the start of play, a command, an answer to a question, and a line that couldn't be read.

The player's root reaches only the groups its holes name, and none of those lead to `phrase`, the group of ordinary code. That is the whole of the protection, so a hole leading there is how to make a debugging console.

`@compile` turns text into a stream. Compiling what a player typed gives them the language, and is the only way to.

## Definitions

```
def shout (words) = say "[words]!"
def at d: (x) + (y) = @add(x, y)
def in condition at e: (x: phrase) is (y: phrase) = @equal(x, y)
def scope held = @contents(player)
replace def shout (words) = say words
```

The body is one phrase after ` = `, or a block. A definition with the same head as another in its group is an error unless it says `replace`, and then everything already using the old one follows the new.

A hole is `(name: kind)`. The kinds:

* nothing: a phrase, run before the body is.
* `code`: a phrase, handed over unrun. `unrun <group>` is the same for any group.
* a group's name: anything matching that group. `many <group>` is a list of them.
* a scope's name: one of the things in that scope.
* `word`, `digits`, `rest` (of the line), `line` (the same, up to a comment), `raw`, `raw except <characters>`: text.
* `fresh`: words that need not mean anything yet.
* `doing` and `does`: an action, as in `taking` and as in `takes`. `doing` is also an event.
* `naming`: words for `@call` to name something by.
* `block`, `declarations`, `variable`, `property`, `symbol`: as the kernel uses them.

`tight` before a group limits it to what groups by level b, and `loose` to what groups after. `untold` leaves out what groups around g, where telling is. `its` reads the hole as if the word `it` came first, and `becoming` reads the word `becomes` as `is`; both take one question, without any `and`. Names introduced in a `private` hole can't be used outside it. `knowing <hole>` after a group makes the names introduced in an earlier hole usable in this one, which is how the body of `when typing "take [item: held]"` can say `item`.

## Guards

```
def in even: (n: number) provided n mod 2 is 0 = n
```

`number` is a group in the standard library: digits, or words up to a million.

What follows `provided` is a condition on what the holes hold. If it fails, this isn't a reading, and the matcher looks for another. Where a word could mean several things, those that pass are kept, so a guard can save a question. The guard is part of the head: the same pattern can be defined several times with different ones.

A command runs as soon as it is matched, so its guards can look at anything in the world. Source runs later, so a guard there is only tried on what can't change by then, such as `6` or `2 + 2`; `gold` is refused.

A list is narrowed the same way, as in `everything in the den where it is edible`. The test calls each item `it`.

## Which reading wins

The reading with the most literal characters; then the one with more things named in full; then the one that passed more guards; then the one using fewer patterns. So a command for `[n: even]` goes before one for `[n: number]`, which can say what was wrong with the rest. A tie after that is an error in source that shows each reading, and a question in play.

A level says when a pattern groups. It is a letter, a before b, or up to 9 either side of one: `b1` is just after b and `b-1` just before it. A hole at the edge of a pattern, of the pattern's own group, takes only what groups by then. A pattern open at an edge is h if it doesn't say, and one closed at both ends is a. Phrases that give a value are b1, so that `count of things + 1` adds to the count. The letters in use are listed at the top of `kernel.cai`.

## Order

A file is read twice. The first pass takes in definitions, declared names and the files it uses; the second runs its statements in order. So patterns and names can be used before the line that makes them, and values can't. Patterns in `blank` (what counts as space) and `skim` (what a line end doesn't end) count from the next line, since dividing a file into lines depends on them.

`use` ignores a file whose words have been read before, whatever its name, spacing or comments. A file is looked for beside the one using it, then in the standard library.

## Now and later

Code without braces runs where it stands. Code in braces is a packet. Naming a hole, variable or property that holds a packet runs it; `@packet(hole)` doesn't. A comma after the head of a phrase like `if` or `while` makes a packet of the phrase after it.

A quote is text and packets. `say` unravels it, and `text of` does so without saying it.

The top level of a story runs in the compiler, and the world it leaves is the story. `initialize` runs for each thing when play begins, and for a thing made in play when it is made. So a random number at the top level is the same for everyone, and one in `initialize` is new each game.

Names are global. The names of holes hide them, decided where the code is written and not where it runs.

`is` tells, except in a `condition` hole, where it asks. A condition can be any value, but never something told.

## Types

A value is nothing, a bool, number, text, quote, packet, thing, property, variable, place, list or stream. Values have types, and variables and holes don't. `@type(x)` and `type of x` give the name of one, and a condition can ask `x is a number`. A quote counts as a text when asked that way. Naming a hole runs it, so asking about a packet in one takes `type of @packet(hole)`.

## While matching

Anything that would change a snapshot is an error while a line is being matched: setting, moving, random numbers, `def` and undo. Speaking is not a change.

## Snapshots

The world is one value: things, variables, patterns, metacharacters, and the state of the dice. Undo is the world before the last turn, restart is the world the compiler left, and save writes the world to a file. All three belong to the host; the VM can only ask. A line that wasn't understood, or that came after the end, is not a turn.

## Rules

```
when putting an item in a container and the coal is hot, say "Too hot!"
when someone (called thief) takes a treasure and thief is not player, say "[The thief] grins."
```

`when`, `before` and `after` take any condition with something happening in it, and it can be written in any order. The rule is kept with whichever actions could make its condition true, so with `or` each side needs an action, and `and` can't join two.

Of the `when` rules of an action whose conditions are true, the closest answers in place of the rest, unless it says `pass`. A rule is closer than another if its condition implies the other's: a crown is a treasure, the player is someone, and anything with a condition added implies the same without it. If neither implies the other, the newest is closer. Conditions are asked again after a `pass`. All `before` and `after` rules run. `stop` ends the action. All the `when` rules of an event run, in the order written.

The preposition is not checked: a rule about putting in the box also answers putting on it.

## Doing

An action and what follows it is a predicate. As a statement it tells: `the guard takes the lamp`. In a condition it asks, and is true while that is going on: `if the guard is taking the lamp`, or `takes`. With no subject it is about the player: `if taking the lamp`. There is no passive.

`player.take lamp` tells too. It finds the action by working out the -ing form of `take`.

## Descriptions

`someone`, `a lit lamp` and `some visible person other than the player` are descriptions: patterns for things, as holes are for words. Asking matches things against them. `(called thief)` after one names what matched, for the rest of the condition and the body, but not out of `or` or `not`. As the subject of a state, a description asks if there is such a thing: `if someone is asleep`.

Telling needs a thing. `random` makes a description into one, as in `someone random in the den takes the lamp`, and it is an error if nothing fits. `someone takes the lamp` can't be read as a statement, and `the guard takes a treasure` is an error when it runs.

## Becoming

```
when the lamp becomes lit and the player is in the cave, say "Bats scatter."
when something (called x) becomes not lit, say "[The x] goes out."
```

`becomes` goes where any condition has `is`, and the rule runs each time that goes from false to true, straight after the change and in the middle of whatever made it. All such rules run. Nothing prevents a rule from seeing a change half made, or two from setting each other off for ever. As a statement, `the lamp becomes lit` is the same as `the lamp is lit`.

Setting up a story, `initialize` included, is not becoming, and neither is undo or restore.

## Looking into conditions

A packet can be asked about without being run. `@implies(a, b)` is whether one condition being true means another is, `@values(condition, place)` is what a variable would have to be, and `@closest(rules)` picks from lists that begin with conditions. They unfold a condition through every definition in it, so it doesn't matter what words it is written in. What they can't work out, such as `x > 5` implying `x > 3`, they treat as unrelated.

`@watch(condition, body)` notes everything a condition looks at while it is asked, and asks again when one of those changes. `@watch-each` asks it of every thing, as `it`. The answers are not kept in the world, but worked out again from it after undo or restore.

## Limits

* `def` works only at the top level of a file. `when typing` works anywhere, play included.
* Numbers are whole.
* There are no doors, light, clothing or conversation in the library, and commands take one thing at a time.
* A misspelt action in `player.prepaer` is found when it runs and not when it is compiled.
* `else` goes on the line its `if` ends on.
* An error in the middle of a long block can name what was expected without saying which pattern wanted it.
