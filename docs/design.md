# Design

What CalmAdventure is and how it behaves. `start.md` and `guide.md` are for learning it. The syntax built into the compiler is `def`, `level`, names, and `@host(calls)`; the rest of the language is made from those in `stdlib/`, beginning with `boot.cai`.

## What things are called

These words mean one thing each, in the docs, in messages and in the debug tools.

What there is:

* **Object**: anything with a name and properties, such as a lamp.
* **Class**: a kind of object. It is an object too, so it can have properties, and what is in the class has them unless it has its own.
* **Property**: a value with a name, kept on an object or a class.
* **Variable**: a value with a name that is on nothing. They are all global, and all in the **variable pile**.
* **Local**: a name that lasts as long as the block it is in, made by `let` or by a hole that was filled. It is never called a variable.

How things are said:

* **Pattern**: a shape of words that means something. `def` makes one, and they are all in the **pattern pile**. A **routine** is a pattern for ordinary code whose holes all take values.
* **Hole**: a gap in a pattern, to be filled. Its **kind** is what can fill it. A hole with no kind takes a value.
* **Group**: some patterns that can fill the same hole. `phrase` is the group of ordinary code.
* **Scope**: a list of objects that can fill the same hole in a command, such as those the player is holding.

What happens:

* **Deploy**: to put a pattern to work, with its holes filled. You make a `say`, and then you deploy it. Each time is a **deployment**.
* **Return value**: the value that a deployment produces, if it produces one.
* **Fact**: code that is true or false, such as `the lamp is lit`. To **evaluate** a fact is to find out whether it is true. To **assert** it is to make it true, and to **retract** it is to make it false.
* **Statement**: code on a line of its own. A fact that is a statement is asserted. Code anywhere else is an **expression**, and is evaluated.
* **Opcode**: a step of the machine's own, below any pattern.

## Streams

A stream is a list of integers. Characters are zero and up. Metacharacters are negative, so nothing a player types can be one.

Source writes a metacharacter as `#name`, and reading source converts it. Any name will do, of letters, digits and hyphens after a first letter; the first use of one gives it a number. A # with anything but a letter after it is only a #, as in `#1`, and `\#` is one before a letter. A quote can't hold a metacharacter. A negative number can also stand for a value, such as an object already worked out.

## The loop

Everything is: take a stream, match it, run the result. `@execute` does it from inside the language, and a match always begins at the group called `root`. The root patterns in `commands.cai` are the start of play, a command, the status line, and a line that couldn't be read. `parser.cai` adds one for the player's reply to "Which do you mean?".

The player's root reaches only the groups its holes name, and none of those lead to `phrase`, the group of ordinary code. That is the whole of the protection, so a hole leading there is how to make a debugging console.

`@tokenize` turns text into a stream. Tokenizing what a player typed gives them whatever `root` lets source do.

`@execute-source` reads text as source, both passes over it, as the Executor does for `phrase + declaration`. So it can have a `def` or a new name in it, and needs nothing in `root`. It returns a list of what the last statement returned and what was wrong, either of which can be nothing. A mistake puts the world back as it was before the text, and takes back what the text said. `run source` in `commands.cai` is how a story uses it. These two, and a hole that leads to `phrase`, are the only ways to give a player the language.

`@typed-line()` is the last command as text. `@current-tokens()` is not always that: when a line can't be read, it is the report, and after `again` it is the command that is done again.

## Several objects at once

`[item: each held]` in a command takes one object from a scope, several joined by `and` or commas, or `all`, which can have a `but`. Only one hole in a command can say `each`. The words come from the groups `everything`, `except` and `and-more`. `all` is the scope `all-held` if there is one, and otherwise the whole of `held`.

`@split-command(line)` takes a command apart. It returns a list with an item for each object, and each item is a list of the object and a closure of the command for it alone. It returns nothing if the player named only one. `do each of` in `parser.cai` goes through them, prints each name without a new line, and stops if the story ends. It is all one turn. An object that is also elsewhere in the command isn't part of `all`, so `put all in box` leaves out the box.

A guard on such a command is tried on each object alone. `all` is narrowed to those that pass, even if that is none of them, but if one that was named fails, the pattern doesn't fit. This is how `take all from box` is only what is in the box:

```
def in command: take/get/remove (item: each removable) from/off (holder: reachable) provided item is in holder = player.take item from holder
```

The same command without the guard comes after it, and takes the rest, so that the action can say `The ruby isn't in the box.` If there is nothing there to take, `take all from box` is `player.take from box`, an action with no noun, so that the box being closed or a rule about it can be what is said.

`all` where only one object can go is reported as `all`, and anything else that can't be read as before.

## def

```
def shout (words) = say "[words]!"
def noise of (x) when x is a dog = "a bark"
replace def shout (words) = say words

def at additive: (x) + (y) = @add(x, y)
def in units: one/a = 1
def at statement: if (test: question) (body: tail using test) = @if(test, body)
```

A `def` adds a pattern to a group. The parts of it, in order:

* `in` and the name of a group. Without this, the group is `phrase`, which is ordinary code.
* `at` and the name of a level, which is the pattern's precedence. Without this, it is worked out from where the holes are. See "Which reading wins".
* A colon, if there was an `in` or an `at`.
* The pattern itself: words, and holes in round brackets.
* `provided` and a guard, or `when` and a test. A guard is part of reading the words, and a test chooses between versions by value when the pattern is used.
* The body, which is what the pattern means: one piece of code after ` = `, or a block.

A pattern in a group can leave out the body, as `def in preposition: to/with` does, where all that matters is that the words are there. Its value is then nothing. In `root`, `command` and `phrase` it can't be left out.

One with the same head as another is an error unless it says `replace`, and then everything already using the old one uses the new. The new one has the old one's level, unless it says another.

A word in a pattern can have alternatives, with slashes between them, as in `one/a`; `\/` is a slash. An equals sign between spaces ends the pattern, so one that is part of it is written `\=`. In the test of a version, one before a literal is part of the test, as nothing can be put in a literal: `when n = 5 = "five"`. Before anything else it could be the end of the test, so if there is another on the line it is an error. Put the test in round brackets, as in `when (n = gold) = "all of it"`, or write `is`. `when typing "hug [x: visible]"` is another way to write `def in command: hug (x: visible)`.

A `def` can also go inside a block, and then it takes effect when the block runs, in the compiler or during play. It is `@define(group, pattern, body)`, with the level and the test after those if it has them, and `when typing` is an ordinary pattern for the same opcode. Its body is a closure, so it can use what `let` made around it. Three things differ from a `def` at the top level:

* It takes the place of any pattern with the same head, without an error, since a block can run more than once. `replace def` in a block means that there has to be one already.
* All of a block is read before any of it runs, so nothing later in the same block can be read with the new pattern. The same goes for all code that was compiled before it, which during play is all of it, except for text given to `@tokenize`. A pattern that is new in play is therefore for commands and what goes in their holes. One that replaces a pattern is for anything: all the code already using the old one uses the new.
* A pattern with `provided` can only be used by what is read during play.

It is part of the world, so it is undone and saved like anything else. A game with one that could run during play keeps all its patterns when it is built. If the pattern is ordinary code, library code isn't put where it is used either, as that could need replacing.

A `def` with `when` is a version of a routine, whatever its holes are called. It has to be a routine, with holes that all take values, since the test is of what those values are. All the versions of a routine are at the same level. In an expression, only the closest version whose `when` is true runs, and its value is returned. In a statement, all the versions whose `when` is true run, from the most general to the closest, and `instead` leaves out the more general ones. It can go at the end of the body or of the `when`, and it is the same version either way. If the body is itself a rule, an `instead` at the end is the version's; to give it to the rule, put the body in braces. A routine that is a fact, such as `(x) is heavy`, is the exception: asserting it runs only the closest version. Closeness is worked out as it is for rules, below.

`def scope <name>` defines a scope. It is a routine that returns a list of objects, and a hole in a command can then have that name as its kind: `[item: held]` takes one of the objects in `scope held`. A scope can't have the same name as a group, since a hole has only the name to go by.

A hole is `(name)`, or `(name: kind)`. The kinds:

* none: a value. The code there is run before the body is.
* `list` and `object`: a value that has to be a list, or has to be an object. This is only needed where what the pattern means doesn't show it: see "Which reading wins".
* `value`: a value that is sure not to be true or false. Unlike those two, it refuses what can't be told. It is how `gold is 5 or 3` is one condition while `gold is 5 or flag` is two.
* `closure`: code, handed over as a closure and not run first. `closure <group>` is the same for any group.
* `about <group>`: only what has something to do with `it`, or with a name from the hole after `using`. A routine that uses `it` counts, as `depends.rs` looks through those. This is how an `and` knows whether it is still in a condition.
* `closure once`: the same, but anything random in the code is picked first, and once. `a random lamp's worth += 1` has to find that worth and then change it, which would otherwise be for two different lamps. It is only for parts of what is in the hole, as the whole of it still has to be code. What is about the item being tested isn't picked first, and nor is anything in braces.
* `question`: code that takes in as much as it can, `and` included.
* a group's name: anything matching that group. `many <group>` is a list of them.
* a scope's name: one of the objects in that scope.
* `quality`: what follows `(x) is` in any fact, so that `(x) is heavy` gives `a heavy item`.
* `word`, `digits`, `rest` (of the line), `line` (the same, up to a comment), `raw`, `raw except <characters>`: text.
* `fresh`: words that need not mean anything yet.
* `local`: words to name something by for the rest of a block.
* `doing`, `does`, `do` and `done`: an action, as in `taking`, `takes`, `to take` and `has taken`. `doing` is also an event.
* `naming`: words for `@bind-name` to name something by.
* `verb`: words that begin with a verb in either form, such as `takes`, `take` or `isn't`. Any word could be one, so one that has no -s, isn't irregular, and isn't the verb of an action or a relation counts for nothing in a reading, and is only a verb if it can't be anything else.
* `memory`: no words. It holds a variable, a new one for each place in the source that uses the pattern, as each `[one of]` needs. Change it only if `@read-only()` is false.
* `exit`: no words. It holds where the routine or rule that uses the pattern ends, for `@return(value, exit)`. It is an error outside one.
* `returning tail`: a body with an end of its own for `return`, as a rule's is. The body of a `def` always has one. A loop's doesn't, so `return` in a loop ends the routine around it. See `leaving.rs` for how.
* `class`: the name of a class or its plural, where nothing nearer has that name.
* `prefixed`: the words of one or more routines and then a property, as in `lowercase name`. It is code that gives what they make of that property of `it`. Any `call` pattern that is words and then one hole will do, if it has no guard. `(owner)'s (what: prefixed)` runs it with the owner as `it`, and `whose` needs nothing of its own, since it reads `its`.
* `block`, `declarations`, `variable`, `property`, `symbol`: as the kernel uses them.

A `many` hole matches its group over and over, each straight after the last, until it doesn't match; none at all is allowed. Each time it takes the longest match, and it never goes back to try a shorter one. Its value is a list of theirs. It stops early at anything in the group with `-end` after its name, if there is one: `text-part-end` is how `[or]` ends a choice.

`up to <level>` after a group limits it to patterns of that level or tighter, and `after <level>` to looser ones. In `(place: phrase up to postfix)`, `lamp's location` needs no brackets and `x + 1` does.

Some holes read their words as if they were others, so that a fact is only written once. `its` puts `@item()` first, `whose` puts `its`, and `past` puts `@item() is`. `becoming` reads `becomes` as `is`, and `denied` leaves out the `not` of `is not`, `was not` or `has not`, or of their plurals. They take one fact, without any `and`.

A `kept` hole holds the number of a memory of its fact, for `@was-true-since`. Names introduced in a `private` hole can't be used outside it. `using <hole>` after a group puts the names introduced in an earlier hole in scope in this one, which is how the body of `when typing "take [item: held]"` can say `item`. For more than one, there are commas between them, as the body of `reduce` has `using so far, item`.

## Statements and expressions

The same code can do two different jobs, depending on where it is written. On a line of its own, in a file or a block, `the lamp is lit` is a statement, and it makes the lamp lit. Anywhere else, it is an expression, and its value is whether the lamp is lit. Code is an expression in brackets, in a hole, and after a word such as `if`.

The last line of a block is what the block returns, so it is a statement if the block is one, and an expression if the block is one.

Most host calls do the same in both. A definition uses these when the two should differ:

* `@fact(value, assert, retract)` has a piece of code for each job. The first gives its value as an expression. The second runs to make the fact true, and the third to make it false. The second and third can be left out, and then using the fact in that way is an error.
* `@and(a, b)`, when asserted, asserts both. `@or` can't be asserted, since it wouldn't be clear which side to make true.
* `@not(a)`, when asserted, retracts `a`. When it is retracted, it asserts `a`.
* `@if` and `@run` treat the code they run in the way that they were used themselves.
* `@assert(a)` runs `a` as a statement, even inside an expression.
* `@deed(value, do)` is for something that happens, such as an action. The second runs every time, even if the first is already true.

If one of these pieces is only a `@panic`, then using the definition in that way is an error when the story is compiled, with that message. `move x to y` returns nothing, and is made with `no value` as its first piece, so `if move x to y` is refused.

```
def at comparison: (where: closure) is (value) = @fact(@equal(where, value), @poke(@address-of(where), value))
def (x) is secure = x is locked and x is not open
```

So nothing is written twice, and a routine made of facts can be asserted if all of them can. `@address-of(code)` is a pointer to what the code names: a variable, a property, where something is, or anything defined as one of those. `@peek` reads what a pointer points at and `@poke` changes it. `@property-address(object, property)` and `@variable-address(variable)` make one from a property or variable held in a hole.

When the story is compiled, `modes.rs` finds statements that have only a value, and expressions that have none. It also refuses a block used as an expression if its earlier lines are facts, since those would be asserted and only the last evaluated. Code that a story makes in play is checked as it runs.

A description is a test when it is evaluated: `the guard` is whether something is the guard. In a statement, it is the object itself, if it names one. That is how `the guard takes the lamp` finds its guard and its lamp, using the same words as a rule about them.

## Guards

```
def in even: (n: number) provided n mod 2 is 0 = n
```

`number` is a group in the standard library: digits, or words up to a million.

What follows `provided` is a test of what the holes hold. If it fails, this isn't a reading, and the matcher looks for another. Where a word could mean several objects, those that pass are kept, so a guard can spare the player a "Which do you mean?". The guard is part of the head: the same pattern can be defined several times with different ones. A pattern can't be used in its own guard.

A command runs as soon as it is matched, so its guards can look at anything in the world. Source runs later, so a guard there is only tried on what can't change by then, such as `6` or `2 + 2`; `gold` is refused.

A list is narrowed the same way, as in `everything in the den where edible`. What follows `where` is the group `test`: any question, in which the item is `it`, or a short form of one about the item. Those are an adjective, a property compared with something, as in `worth > 3`, and a place, as in `in the den`. They can be joined with `and`, `or` and `not`. If `worth` could be read as the item's or on its own, it is the item's.

## Which reading wins

The reading with the most literal characters; then the one with fewer objects in its scope holes, so that a command written out in full goes before one that could take the same words as an object; then the one with more objects named in full; then the one that passed more guards; then the one with fewer values that can't be a condition, such as objects and numbers, as a side of an `and` or an `or`; then the one using fewer patterns. So a command for `[n: even]` goes before one for `[n: number]`, which can say what was wrong with the rest. A tie after that is an error in source that shows each reading. In play, the reading that uses the newest pattern goes first, so a story's command goes before a library's that fits as well. If what is left is a choice between objects, the player is asked. `replace def` keeps the place of what it replaces.

Where a phrase or declaration has `is`, `was` or `has`, the source can say `are`, `were` or `have`: `(x) is heavy` reads `the guards are heavy`. It counts as the singular would, which is fewer characters, so a pattern that does say `are` goes first. `becomes` can be `become`. Nothing checks which of the two suits a name. A class is one object, so `coins are lit` gives every coin a property when it is asserted, but is only about the class when it is evaluated.

A pattern's level is its precedence. From the tightest, they are `primary`, `postfix`, `call`, `infix`, `narrowing`, `gathering`, `multiplicative`, `additive`, `clause`, `comparison`, `not`, `and`, `or`, `assignment` and `statement`. The kernel adds `narrowing`, for `where` and its like, and `gathering`, for routines about a list that can end with one of those. The others are built in; the top of `kernel.cai` says what goes at each. A hole at the edge of a pattern, of the pattern's own group, takes only what binds at least as tightly. Operators are left associative. Without `at`, a pattern for code is `comparison` if it has `is` or `are` in it. If not, it is `primary` if it is closed at both ends, `call` if it only ends with a hole, and `infix` if it begins with one. In any other group, a pattern is `statement` if it is open at an edge, and `primary` if it isn't. So `count of things + 1` adds to the count, and `flag is a and b` is `(flag is a) and b`.

Code gives an object, a number or text, a list, or only true or false, and a hole may only have room for one of those. A reading that puts one where only another can go is no reading. So in `a random lamp whose worth > 3`, `whose` can't be about the lamp that is picked, as it narrows a list. An adjective is only true or false, so `lit > 0`, `lit is 1` and `lit is the lamp` are never readings either, which lets the condition in `count of lamps where lit > 0` stop at `lit`. It has to have been declared as an adjective, and not as a property. The same goes for a comparison, so in `count of lamps where oil > 3 > 0` the condition stops at `3`.

This can also let a hole take more than its level would. If a `call` pattern ends with a hole, and nothing at that level could go in it, the hole takes an `infix` phrase, and the shortest that could. Some text has no first item, so `first of "a b" split by " "` is the first of what is split. `first of L sorted` is still `(first of L) sorted`, as `L` has a first.

Nobody has to say which a pattern gives or takes, as `gives.rs` works it out from what it means: `@filter` gives a list and has to be given one, `@less` gives a truth, and `@if` could give either of its branches. A routine gives what its last line does, or what any `return` in it does. What can't be told could be anything, and is never refused. That includes the name of a class, which can stand for all of it. A hole can say `list` or `object` where the need for one is out of sight, such as inside an `@if`. Since the library is read with this too, replacing what one of its routines means has everything that uses it read again.

A level only limits holes that take ordinary code. A `question`, a `tail`, or a hole for another group takes as much as it can, whatever the level. So a pattern that begins or ends with one of those should say `at statement`, as `if` does. If it doesn't, something like `halve 2 + 2` could be read in two ways, which is an error.

`level power is before multiplicative` adds a level, just tighter than that one, and `after` one just looser. It goes at the top level of a file, before the patterns that use it.

## Dividing up a file

Most languages have a lexer, which knows what comments, strings and brackets are before anything else happens. Here those are patterns like any other, so the matcher has four groups that it uses for itself:

* `whitespace`: what counts as space, besides spaces and tabs. Wherever a pattern allows a space, anything in this group can be there too, and is ignored. Comments are the only one: `def in whitespace: //(text: rest)` in `boot.cai`.
* `delimited`: what a statement can continue through. The compiler has to know where each statement ends before it can read any, and a statement ends at the first line end that isn't inside one of these. There are two, a block in braces and a quote.
* `continuing`: what a line can begin with to go on with the statement above it. There can be empty lines and comments between them. There are two, `else` and `elif`, in `kernel.cai`.
* `string`: a quote. The `delimited` patterns use it, and so does the check for whether two files are the same, since spacing counts inside quotes.

To find the end of a statement, the compiler goes along it a character at a time. At each, it passes over any `whitespace`. If it is then at a line end, the statement is over, unless the next line that isn't empty begins with something in `continuing`. Otherwise it tries `delimited`: if something there matches, it goes to the end of that, and if not, on by one character. So with

```
when typing "wave" {
  say "Hello }"
}
```

it goes over `"wave"` as a quote, and from `{` to its own `}` as a block, in which the other `}` is inside a quote and doesn't count.

All that is used is where a match ends, so these are patterns with no body. Nothing is understood at this stage: the end of `{ nonsense }` is found perfectly well, and the mistake is found when the statement is read.

`braces`, `quotes` and `brackets` aren't special. They are helpers for what can be inside a block, a quote, and the square brackets in a quote. They are separate because different characters matter in each. They refer to each other, which is how the code in a quote's square brackets can have a quote of its own.

All of these but `continuing` are in `boot.cai`, which is read before every story and explains them step by step.

A new kind of bracket or quote only needs to be in `delimited` if it can go over a line end, or have an unmatched brace or quotation mark in it.

## Order

A file is read twice. The first pass takes in definitions, declared names and the files it uses; the second runs its statements in order. So patterns and names can be used before the line that makes them, and values can't. Patterns in `whitespace`, `delimited` and `continuing` count from the next line, since dividing a file into lines depends on them.

`use` ignores a file whose words have been read before, whatever its name, spacing or comments. A file is looked for beside the one using it, then in the standard library.

The library is in two halves. `ministdlib.cai` is everything that doesn't depend on there being places, for a game with no rooms. `stdlib.cai` is that, with `world.cai` and `verbs.cai` after it.

The small half, in order:

* `kernel.cai`: what code means. `boot.cai`, before it, is where statements, blocks and quotes end.
* `objects.cai`: objects, properties, classes and `a new ...`. It needs only the kernel.
* `names.cai`: `entity`, `item`, `gen-actor`, `person`, the player, the property `description`, and names and pronouns in text.
* `descriptions.cai`: `someone`, `a lit lamp`.
* `commands.cai`: the root patterns, which are `when typing`, the turn, undo and the like, and a line that can't be read. It needs only the kernel.
* `actions.cai`: actions, events and rules, with `winning` and `losing`. It replaces some of the routines in `commands.cai`.
* `parser.cai`: commands about objects, such as `it`, `all` and "Which do you mean?". It replaces some too.
* `numbers.cai`: numbers as a player types them.

`world.cai` has rooms, `location`, `contents`, the map, and what can be seen and reached. `verbs.cai` has the usual actions, such as taking and going. The small half never mentions a place. Where it depends on one, it calls a routine that these replace:

* `everything visible` is everything there is, until `world.cai` makes it what is in the room or carried. `is visible`, `[item: visible]` and what `report` says of others all go by it.
* `scope all-visible` is what `all` means there. `world.cai` leaves out scenery.
* `opening scene` is what is shown after the introduction, which is nothing until `verbs.cai` has the player look.
* `status line` and `complaint about (report)` are plain, until `world.cai` has more to say.

## Now and later

Code without braces runs where it stands. Code in braces is a closure. Naming a hole, variable or property that holds a closure runs it; `@closure(hole)` doesn't. A host call that takes code, such as `@filter`, `@with-it` or `@poke`, is handed what is in a hole and runs it itself, so `@closure` is only needed when putting one in a list. A comma after the head of a phrase like `if` or `while` makes a closure of the phrase after it.

A quote is a template: text, and a closure for each hole. `say` renders it, and `text of` does so without saying it. So do the tests of text, which are `is`, `contains`, `starts with`, `ends with` and `is empty`. Capitals matter in all of them.

The top level of a story runs in the compiler, and the world it leaves is the story. `initialize` runs for each object when play begins, and for an object made in play when it is made. So a random number at the top level is the same for everyone, and one in `initialize` is new each game.

Names are global, apart from holes and what `let` makes. Those hide global names, decided where the code is written and not where it runs.

## Variables and properties

```
chips is 100
deck is a list
suit, rank and worth are properties
card's worth is 1
let c be a new card with suit "hearts", rank "ace" and worth 11
let s be a new sword with name "rusty sword"
let d be a new dog with name "Rex", article "" and age 3
s's name is "blade of doom"
```

`name` and `article` are properties of every object. `name` is what is printed and what the player can type. It can be changed, but it can't be empty, and source goes on using the name an object was declared with. The VM keeps it as the object's own name, not with its other properties, and a new object starts with its class's.

At the top level, `chips is 100` declares a variable if nothing else in the file has that name, wherever in it that is. What follows `is` has to be a value, so `the lmap is lit` is an error and not a new variable. Inside a block, a rule or a routine, an unknown name is always an error. `gold is a number` declares one too, starting at 0; the types say only what a variable starts as. A property given to a class is inherited by everything of that class.

`suit is a property of cards`, or `wild is an adjective of animals`, says which class one belongs to. Giving it to anything else is an error, when the story is compiled if it is done there, and otherwise in play. Reading it is never an error, and nor is retracting it: `the mat's suit` is nothing, and `the mat is not wild` changes nothing. It can be said more than once, for several classes. In the library, `open`, `openable`, `locked`, `lockable`, `fixed`, `scenery`, `edible` and `matching key` belong to items.

A class can be called by its plural wherever its name could be, unless something else has that name: a variable, object, routine or hole does. It is worked out from the name, and `the plural of octopus is octopodes` adds another. That line doesn't make octopus a class or an object. It only gives the noun a plural, which the class has too if there is one, whichever line comes first.

`the large bedroom is also called "bedroom"` gives an object a second name, for the player and for source, above that line as well as below it. In source it gives way as a plural does, so a story can have a variable `n` though north is also called that. A name that several objects are called by this is only for the player. Source never takes part of a name for the whole, or declaring a small bedroom would change what `bedroom` meant elsewhere. One made in play, or with a hole in it, is only for the player too.

```
owner relates many items to one person, with inverse belongings
friends relates many people to many people, undirected
the ring's owner is the king
if the king's belongings contains the ring, ...
Bob's friends contains Ann
add Zed to Bob's friends
```

A relation is a pair of properties, which hold the same links from either end. The VM keeps the two in step (`relation.rs`), and either can be changed. An end with `one` holds an object or nothing, and an end with `many` holds a list, with nothing in it twice. A new link where there is only room for one takes the place of the old. In play, a new link goes at the front of a list, wherever it was added; before that, lists are in the order objects were declared. Say what a property relates before giving it to anything. Neither end is inherited, and each belongs to the class it was declared with. `nothing's owner` is nothing, and `nothing's belongings` is empty.

With no inverse, the VM makes one that can't be named. `undirected` makes the property its own inverse. `without loops` makes it an error to link something so that it leads back to itself. `belongings is the inverse of owner` is short for many to one, between objects of any class.

`to use and to be using mean using` gives a relation verbs. It adds `uses`, `use`, `is using` and `are using` to the group `relating`, and `doesn't use`, `don't use`, `isn't using` and the like to the group `unrelating`, each standing for the property. `(x) (how: relating) (y)` is then a fact: `x's using` contains `y`, or is `y` if there can only be one. This happens in the first pass, so a verb can be used above the line that makes it. In a reading, each word of such a verb counts as a name, as an action's does, so that `Ann looks up to Bob` isn't looking.

Where objects are is `location relates many entities to one entity, with inverse contents, without loops`, a line of `world.cai`. `x is in y` is `x's location is y`.

```
the link from Leeds to York by roads is 25
the path from Leeds to Hull by roads
the distance from Leeds to Hull by roads for Ann
The oak door is a door between the hall and the study
the route from the hall to the cellar for the guard
```

A link can carry a value, kept in the World apart from both ends. It can be named from either end, and it goes when the link does. What belongs to only one end is a property instead.

A path is found by the VM (`path.rs`), with Dijkstra's algorithm. What a link costs is a routine, `cost of (how) from (here) to (there) for (who)`, called once at most for each link. It returns `nothing` where there is no way, and a cost below 0 is an error. Of paths that cost the same, the same one is always chosen. A rule that watches a path runs again when a link, or anything the costs looked at, changes.

`X is a direction` makes X a many-to-one relation between rooms, kept under the direction itself, so two directions can lead to one room. A door is a value carried by those links, both ways round. It has no location: `everything visible` adds the doors of the room the player is in. `the path` between rooms with no `by` is by every direction, and `the route` is the same as directions.

`let` names something for the rest of the block it is in. It can be changed as a variable can, with `is`, `=` and `+=`. Each time through a loop, and each call, has its own. It is a pattern like any other: a hole of the kind `local` makes the name, and what the body gives is its first value. It works only as a line of a block.

A closure or template that uses a `let` can outlive the block, and still finds it. The value is part of the world, so undo and saving include it.

## Names and pronouns

`@mention(x)` notes that something has been named, and `@mentioned()` lists what has, the latest first. `[the x]`, `[a x]` and pronouns all do it. So does an action, with what it is done to or else who does it, and a quote read from a property, with the object it was read from. `[they]` is the first in the list. Typed pronouns are the first that fits and is in the right place, except that `it` is what the player last did something to.

Pronouns are kept in the property `pronouns`, as the name of a set or a list of five. `article` holds what comes before a name in place of `a` or `an`, and declaring `some milk` sets it. `""` is for no article at all, `the` included, and declaring `Bob` sets that. Both can be given to a class.

A class whose article is `""`, as `person`'s is, only says so of objects that are given a name after they are made. `a new person with name "Ada"` is Ada, but `The guard is a person` is still the guard, and `a new person` is a person. For a captain, say `with name "captain" and article nothing`.

`[about x]` mentions `x` and prints nothing.

`[the actor takes]` is read as a name and a verb, and not as a test of whether the actor takes something.

`[, takes]`, `[and takes]` and `[, and takes]` give another verb to whoever had the last one, and mention them as a pronoun would. The words that can be there are the group `conjunction`, and `def in conjunction: plus = "plus"` adds one. The variable `last subject` holds who that was, and not `@mentioned()`, so that objects named in between make no difference. `last agreement` is whether the verb was as it is with *they*: a name and a pronoun can differ in that for the same person. `[about x]` changes neither.

`[s]` and the verbs in the group `counted-verb` go with the last number. The renderer keeps that, for one `say` at a time, as it isn't a fact about the world: undo and saving leave it out. A template inside another shares its number, and `text of` keeps its own. `[s]` has to change a word that has been rendered already, so it is `@make-plural()`, which asks the renderer to do it once the hole is done.

## Lists

```
[1, 2, 3]    [1 to 13]    []
for each n in 1 to 13, ...    repeat 2 times, ...
for each dog in the kennel (x), ...    for each lit lamp, ...
all dogs in the kennel    all dogs within the kennel    all dogs in L
add x to L    remove x from L    shuffle L    draw from L
count of L    first of L    last of L    item 3 of L    random item of L
total of L    highest of L    lowest of L
L sorted    L reversed    L without x    shuffled L    L joined to M
L where lit    L that are not lit    L whose worth > 3    L where it > 3
all lit lamps    lamps that are lit    each of L as x, ...
all lamps and vases in the den    gates for which the player holds the key
lamps with worth 5    all lamps with the highest worth    the lamp in the attic
all of L    some of L    a random item of L where it > 3
every worth of L    total worth of L    highest worth of L    L sorted by worth
if L contains x    if L contains a card whose worth is 1
```

What follows `for each` is a class, with adjectives before it and conditions after, or else a new name. Only what the source has said is a class counts as one. `every` is the same as `each`. `in` takes a list, or an object, which stands for its contents.

As values, `all`, `each` and `every` are one pattern, and `some` is that with an error if the list is empty. `random` picks from the list once every condition has been applied. `each lamp is lit` is still about each lamp and not about a list, since no list can be lit. `there are some` and `if some lamp is lit` only ask, so they are false and not an error if there are none. The test `every_way_of_asking_takes_every_condition` has all of these with each kind of condition, and anything new of either sort should be added to it.

The words before a condition are one group, `whereby`: `where`, `whose`, `for which`, `that is` and `that are`. They all mean the same, so anything that takes one takes them all. `whose worth > 3` with nothing joined to it is read by a shorter pattern, `closure whose phrase`, which is also what lets a fact come after it: `every lamp whose worth > 3 is lit`.

A condition can have an `and` or an `or` in it, as long as what is after that is about the item too. In `there is a lamp whose worth > 3 and Bob is asleep`, Bob is no part of the lamp's condition. This is the same whatever the list is for. `gates where it is shut and the player holds the key` is all one condition if `holds the key` is defined with `its` or `it`. In round brackets, anything can be in a condition.

Something random in a condition is picked once, and every item is tested with that: `lamps whose worth > a random lamp's worth`, `all lamps in a random room`. In braces, it is picked again for each: `L where it > {a random number from 1 to 6}`. A routine of your own that picks something counts, as does one that takes the first of a list. The holes that descriptions of a list go in are `closure once` for this.

Kinds can be joined too, in the group `sorts-of`. `lit lamps and vases in the den` has the lit lamps and all of the vases, as an adjective is part of its own kind, and only what is in the den, as that comes after them all. `and` and `or` are the same there, since nothing is both a lamp and a vase.

`the` with a description is the one object that fits, and it is an error if there are more or none. Something of exactly that name goes first. `the lamp` is therefore the only lamp, if there is a class of them, and `a lamp` is how to say something about them all.

`in` can have several places after it, joined by either word, or another trait: `lamps in the den or the attic`, `a lamp in the den and lit`. `with the highest worth` picks from what is left once everything else has been applied, whichever side of it that is on, and leaves out whatever has no worth. `each lamp's worth` is a list, and `each lamp's worth is 3` is about each of them.

`some`, `every`, `each`, `all`, `no`, `random`, `for each` and `where` all look for objects in the same way. One part of the condition gives a list to begin from, and each object in it is tested with the whole condition. A part can give one with `@begin-from`, which has the test, the object that is tested, a rank and the list:

```
def (x) is among (place) = @begin-from(@contains(those in place, x), x, 1, those in place)
def (x) is one of (class) = @begin-from(@is-instance(x, class), x, 2, [class] joined to @instances(class))
```

The lowest rank is used, and with two of the same rank, the first written:

1. What is in one place, or linked to one object: `all dogs in the kennel`, `dogs that are big and in the kennel`, `a ring that Bob uses`.
2. What is of a class: `big dogs`.
3. Every object, if no part gives a list.

The rank is not the level of the pattern. A level is how tightly a pattern groups, and `a dog` and `big` are both `primary`, though only one of them gives a list. Nor does the list used depend on which is shorter, since the objects are found in the order of the list, and that order shouldn't change because something was dropped in the kennel. An order that matters can be asked for with `sorted by`.

What is being tested is `@item()`, and is only `it` inside a condition that says so: one after a `whereby`. Anything else in a description leaves `it` as it was. So in `rooms where there is a lamp in it`, `it` is the room, though each lamp is being tested. A new pattern for descriptions, such as one in the group `trait`, has to say `@item()` and not `it`.

Only `and` is looked into. `in the kennel or big`, `not in the kennel` and `whose owner is Bob` go through every dog, in the order they were made. For the last, write `in Bob's belongings`. A list that is narrowed always keeps its own order.

`draw from` takes the first off the list and returns it. `remove` and `without` take away one of what they are given and not all. Those with `worth` in them are for lists of objects, by any property. A list is written on one line.

Adding to either end and drawing take the same time however long the list is. `remove`, `without` and `contains` look through it from the front. `L joined to M` and `L without x` make a new list, so in a long loop `add x to L` is much quicker than `L is L joined to [x]`.

A list is a value, so changing one in one variable changes no other. It is only copied when it has to be: the first time it is changed in a turn, for undo, or when something else has it too. Objects that can only be in one place, such as cards, are often better put in another object than in a list: `move a random card in the deck to the hand`.

The contents of something, such as a room or what the player carries, are listed with the latest to arrive first. What has been there since before play comes after those, in the order it was written.

## Types

A value is nothing, a bool, number, text, template, closure, object, property, variable, pointer, list or stream. Values have types, and variables and holes don't. `@type(x)` and `type of x` return the name of one, and `x is a number` tests for one. A template counts as a text in that test. Naming a hole runs it, so finding the type of a closure in one takes `type of @closure(hole)`.

## While matching

Anything that would change a snapshot is an error while a line is being matched: setting, moving, random numbers, new commands and undo. Printing is not a change.

## Snapshots

The world is one value: objects, variables, patterns, metacharacters, and the state of the dice. Undo is the world before the last turn, restart is the world the compiler left, and save writes the world to a file. All three belong to the host; the VM can only request them. `@input()` waits for a line in the middle of a turn, and where the turn has got to is not part of the world, so nothing can be saved until it is over. A line that wasn't understood, or that came after the end, is not a turn. A saved game can only be restored in the story it was saved in, and changing the source makes it another story.

`the dice are fixed` at the top level of a story makes its random numbers the same each time it is played, for testing. `ca build --release` leaves that out.

## Story files

A `.cax` file is the world the compiler left, made smaller in three ways (`pack.rs`, `inline.rs`, `file.rs`):

* Library code is put where it is used. `n + 1` is a pattern in the library, and in a story file it is the host call that adds. This is most of what makes play quick. The story's own `def`s stay as they are, so a mistake in play can still say which of them it was in.
* Whatever play can't reach is left out: the source, and most of the library, which is patterns for reading source. A story that can read source while it is played keeps everything. One that could use another file in play also has nothing put in place, because that file could replace it.
* It is compressed.

Code is bytes (`code.rs`), and `cavm.md` describes them and the file in full. Names are kept in a table that the whole file shares. Another table has the name of each host call that is used, so a version of CalmAdventure with more of them, or in another order, can still play the file. The file starts with the number of its format, and a different one is refused; a story is then compiled again from its source. That number changes when what the world is made of does.

`ca list story.cax` writes a file out to be read: its size, objects, variables, patterns and code. It takes a `.cas` as well, and shows what would be in the file.

A file has the line each part came from, for messages about mistakes. `ca build --release` leaves those out.

## Playing for another program

`ca glk story.cax` plays over the part of RemGlk's JSON protocol that a game of lines needs (`glk.rs`). There is a window for the story and one for the status line, and the other program is asked which file to save in or restore.

Intfic has no `ca`, but the same thing as a DLL (`dll.rs`), since starting a program took longer than compiling most stories does. `ca_start` takes the arguments that `ca` would, as JSON, and does what they say on a thread of its own. `ca_send` and `ca_next` pass the messages, and the last to come is `{"type": "ended", "output": "...", "error": null}`. It never calls the other program back, which asks for messages when it likes.

With no process to kill, a thread has to end itself. `stop.rs` has a flag for each, and whatever could go on for ever looks at it each time round: calling a pattern, `while`, matching, and the checks of a compile. A new loop that a story could keep going needs `stop::check()` too. A panic ends only its session.

The status line is what the root pattern `#status` prints. A story changes it with `replace def status line = "[location of player]"`.

An update can have two things that RemGlk's don't. `sounds` is a list of what was played since the last one, each `{"file": "door.ogg", "volume": 50}`, or `{"stop": true}` for all that are playing. `music` is the same, or null for none, and is only there when it changes. The other program finds the files, beside the story, and plays them. A sound happens and is gone, but the music is part of the `World`, so undo, restart and restore put it back to what it was.

## Debugging

Between turns, the other program can also send `{"type": "debug", "id": 1, ...}`, and gets a `debug` with the same id back. RemGlk has nothing like it. `debug.rs` lists the requests:

* `open` returns what is inside a node of a tree: the variable pile, objects and the pattern pile, or the last turn. In a turn, each deployment has its holes, what it deployed itself, and its opcodes if it had any of its own. Nodes are made as they are opened, so the tree can go round for ever: a lamp is in a desk that has a lamp in it.
* `find` looks for a line by how it begins, and returns the way there. It goes outward from a place: beside it, inside it, inside what is beside it, then the same from whatever it is in. Everything has one place of its own, so references aren't followed, except from where the search began.
* `edit` and `set` change a value. They go through the same setters as the story does, so that both ends of a relation agree and rules about `becomes` run. A change is a turn as far as `undo` is concerned. One that goes wrong never happened.
* `read` returns how a line would be read, what else fits it and why that lost, and what nearly fits.
* `execute` runs a line as a statement, read with the patterns of any one group, and returns its return value. `groups` lists the groups, after `phrase + declaration`, which isn't one. A line in that goes through both passes, as a line at the end of the source would (`run_in_play`), so it can be a `def`, a new object or variable, or several lines. `initialize` then runs for each new object, as it did for the rest when play began. In `phrase` the line is only ordinary code. In `command` it is a command without the turn around it. In `root` it is a signal, and `#name` is a metacharacter. As with `set`, a line that goes wrong never happened, and one that changed something is a turn to undo.

A turn isn't recorded as it is played. To look into the last one, it is played again from the snapshot before it, on the side, with the same dice and the same lines for `@input` (`trace.rs`). So nobody pays for it who doesn't look.

A story file lacks what play can't reach, so the patterns in it are only some of them, and nothing new can be read, such as a template. `ca build --debug` and `ca glk story.cas --debug` keep everything, and `whole` is then true in each response. The story plays the same, only slower.

## Completion

`complete.rs` says what could be written at a place in a source, for an editor. It has a story's files as they are in the editor, saved or not, and two things to go by:

* The group `autocomplete` says what there is. When a story has been read, every statement in it and in its library is matched with that group, and its patterns offer names with `@autocomplete-offer`. A new way of declaring something needs a pattern there as well as in `declaration`. `tests/complete.rs` checks that the library offers everything in the example games.
* The matcher says what fits. What is before the place is matched, and it notes every element of a pattern that there was nothing left for (`Matcher::stops`). A hole among those says which kinds of name can go there, and a word can be written itself. So nothing has to be tried.

What fits comes first, then what is most reasonable. That is up to the offer, and for a word it is mostly how often the source has it.

The statement around the place is left out while the rest is read, as it is seldom finished, and mistakes elsewhere are passed over. What it would declare is declared after that, for reading it only, so that `The lamp is a` can go on. The story is kept until something outside that statement changes: reading one takes about 30 milliseconds, and each place after that takes two.

F1 asks for what is at a place instead. Then the statement is read too, to see which pattern a word is used for.

## Rules

```
when putting an item in a container and the coal is hot, say "Too hot!"
when someone (called thief) takes a treasure and thief is not player, say "[The thief] grins."
```

An action has four stages, and a rule can be about any of them:

* `when trying to take the lamp`: before it happens. `before taking the lamp` is the same.
* `when taking the lamp`: how it is done.
* `when the player has taken the lamp`: it worked. `after taking the lamp` is the same.
* `when failing to take the lamp`: it was stopped, in the trying or the doing.

`refuse "Mucky!"` says something and stops, in the first two. `refuse player` says it only if the player is the one doing it.

Every rule adds to the others, unless it ends in `instead`:

```
when the player has taken the crown, say "It's heavy."
when the player has taken the crown, say "You lift it with both hands." instead
when opening the letter, say "You slit it open." instead
when trying to take the statue, say "You heave." instead
```

The first is said after "Taken.", and the second in place of it; the crown is taken either way. The third does the opening itself. The last skips the library's checks, so that even something fixed can be taken. If the action isn't to happen, the word is `refuse`, or the player will count as having done it.

`instead` replaces the rules at the same stage that are less close, and closer ones still run. A rule is closer than another if its condition implies the other's: a crown is a treasure, the player is someone, and anything with a condition added implies the same without it. If neither implies the other, the newest is closer.

Which rules run is settled before any of them do, so `instead` belongs to a whole rule, and when it applies goes in the condition. The closest go first in the trying and doing, and last in the other two and for events, so that what a story adds is said after what the library says.

The library refuses in the trying what is wrong at the moment, such as a box being locked, and in the doing what can't be done with an object at all, so a story can do that instead. The text for an action that worked is printed by a rule of its own at the third stage, which prints nothing if the doing was done instead.

A rule takes any condition with something happening in it, and it can be written in any order. The rule is kept with whichever actions could make its condition true, so with `or` each side needs an action, and `and` can't join two. `has` is a moment only if nothing else in the condition is one: `when dropping the lamp and the player has taken the crown` is about dropping.

The preposition is not checked: a rule about putting in the box also runs for putting on it.

## Doing

An action and what follows it is a fact. As a statement, `the guard takes the lamp` does the action. As an expression, it is true while the action is being done: `if the guard is taking the lamp`, or `takes`. `Take` means the same as `takes`. With no subject it is about the player: `if taking the lamp`. There is no passive.

`player.take lamp` does the action in an expression as well as in a statement. It returns whether the action worked: false if something stopped it in the trying or the doing. The action is found from the -ing form of `take`.

`lamp.weight` is the lamp's weight, if there is no action of that name. An action's words count as named in full and a property's don't, so the action wins wherever each is declared.

## Descriptions

`someone`, `a lit lamp` and `some visible person other than the player` are descriptions: patterns for objects, as holes are for words. Evaluating one tests an object against it. `(called thief)` after one names what matched, for the rest of the condition and the body, but not out of `or` or `not`. As the subject of a state, a description is true if any object fits: `if someone is asleep`.

A statement has to be about a particular object. `random` makes a description into one, as in `someone random in the den takes the lamp`, and it is an error if nothing fits. `someone takes the lamp` and `the guard takes a treasure` can only be expressions, as in the test of a rule.

A class alone is the exception. `a dog is fierce` on a line of its own is about the class, and so about every dog.

## Becoming

```
when the lamp becomes lit and the player is in the cave, say "Bats scatter."
when something (called x) becomes not lit, say "[The x] goes out."
```

`becomes` goes where any condition has `is`, and the rule runs each time that goes from false to true, straight after the change and in the middle of whatever made it. All such rules run. Nothing prevents a rule from seeing a change half made, or two from setting each other off for ever.

`when Bob uses the ring`, with the verb of a relation and nothing else, is the same. With anything beside it, it is a condition, as `is lit` would be: reading it so takes one more pattern, so alone the moment wins.

Setting up a story, `initialize` included, is not becoming, and neither is undo or restore.

## The past

```
each turn unless the player was waiting, say "The clock ticks."
if the lamp was lit in the last 3 turns, say "You smell smoke."
if the player has taken the crown, say "You still feel its weight."
```

`was` means at some point this turn, and `has` means at any time so far. `in the last 3 turns` counts this one, and `ever` is from the start of play. Something still so counts as having been.

What was done is what worked: a player stopped from waiting was not waiting, but `was trying to wait`. Every different deed is kept in the world, with the last turns it was tried and it worked. The descriptions in a condition about the past are matched against objects as they are now.

Whether something was so, as in `the lamp was lit`, is followed from the start of play, so the fact must be known when the story is compiled. The object needn't be: `x was lit` follows it for every object. `the lamp was in x` is an error, and so is using it with anything but an object.

The library knows the pasts of common irregular verbs. `"shewn" is the past of showing` adds one.

## Looking into conditions

A closure can be examined without being run. `@find-triggers(condition, pointer)` returns each way a condition could be true, as what a variable would have to be, and `@run-rules(rules, general first)` runs a list of rules as above, which means finding whether one condition being true implies another is. They unfold a condition through every definition in it, so it doesn't matter what words it is written in. What they can't work out, such as `x > 5` implying `x > 3`, they treat as unrelated.

`@watch(condition, body)` notes everything a condition looks at while it is evaluated, and evaluates it again when one of those changes. `@watch-each` evaluates it for every object, as `it`. The results are not kept in the world, but worked out again from it after undo or restore.

## Limits

* `level` works only at the top level of a file.
* A hole with no kind holds a value, so a routine can't change a variable that it is given. That takes a `closure` hole.
* `>` and the like need numbers, so `(x) is heavy` can only be used with what has a weight. Give the class one.
* Numbers are whole.
* `act is taking` tests whether `act` is doing the taking, as `the guard is taking` does. To test which action a variable holds, put the action first: `taking is act`. To put one in a variable, say `act is the action taking`.
* There is no light, clothing or conversation in the library.
* A line that begins with the word `else` or `elif` is always part of the statement above it, so nothing whose name begins with either can be declared at the start of a line.
* An error in the middle of a long block can name what was expected without saying which pattern wanted it.
