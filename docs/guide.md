# Objects and routines

How to do object-oriented things in CalmAdventure, and every way of writing a routine. `design.md` is the reference for the rest.

Each example is a whole story once it has these three lines above it:

```
use stdlib.cai
The den is a room
play begins here
```

`tests/guide.rs` runs them all and checks what they say. In the examples of play, the lines that start with `>` are typed.

## Objects

If you know another object-oriented language:

* A class is a kind, and a kind is itself a thing.
* A field is a property.
* A method with no arguments is a property holding a packet.
* A method with arguments is an action, and its rules are the versions of it.
* A constructor is `initialize`.
* `this` is `it`, or `the actor` in a rule.
* Overriding is a rule that ends in `instead`. Without `instead`, the other versions run too.
* A mixin or an interface is an adjective.

Nothing is private.

### Kinds

```cas
animal is a kind of item
animal's legs is 4
dog is a kind of animal
Rex is a dog
Tripod is a dog
Tripod's legs is 3

say Rex's legs
animal's legs is 5
say Rex's legs
say Tripod's legs
```
```says
4
5
3
```

A property is looked for on the thing, then on its kind, then on that kind's kind. Nothing is copied when a thing is made, so changing the kind changes everything that hasn't a value of its own. A property nobody has set is `nothing`.

A kind has one parent. For something that cuts across kinds, use an adjective, which any thing can have. Both can change in play: `the statue is a person` changes its kind, and it keeps the properties that were set on it.

```cas
animal is a kind of item
dog is a kind of animal
wild is an adjective
Rex is a dog
Tom is an animal
Tom is wild

if Rex is an animal, say "Rex is an animal."
if Tom is not a dog, say "Tom is no dog."
say all instances of animal
say all instances of animal where it is wild
```
```says
Rex is an animal.
Tom is no dog.
Rex and Tom
Tom
```

A list in a property is a value like any other. Adding to one thing's list never changes another's, even if both began with the kind's.

```cas
person's notes is []
Ann is a person
Bob is a person
add "milk" to Ann's notes
say count of Ann's notes
say count of Bob's notes
```
```says
1
0
```

### Making things in play

```cas
coin is a kind of item
coin's worth is 1
coin's year is 0
to initialize coin, its year is a random number from 1900 to 1999
when typing "mint" {
	let c be a new coin with worth 5
	move c to player
	if c's year > 1899, say "A coin worth [c's worth]."
}
```
```play
>mint
A coin worth 5.
>i
You are carrying a coin.
```

`a new coin` makes one, `with` sets its properties, and then `initialize` runs with the new thing as `it`. Things written in the source are initialized when play begins. Only the closest `initialize` runs: one for a kind of coin replaces the one for coins. To have both, put the shared part in a routine and call it from each.

A new thing has its kind's name unless you give it one. `called` is for an ordinary name, and `named` for a proper one, which takes no article. The name can be any text, such as what the player typed.

```cas
dog is a kind of item
sword is a kind of item
dog's age is 1
when typing "forge" {
	let s be a new sword called "rusty sword"
	s is also called "blade"
	move s to player
	say "You forge [a s]."
}
when typing "adopt [words: rest]" {
	let d be a new dog named words with age 3
	d is also called "dog"
	move d to player
	say "You adopt [the d], who is [d's age]."
}
```
```play
>forge
You forge a rusty sword.
>adopt Old Yeller
You adopt Old Yeller, who is 3.
>i
You are carrying Old Yeller and a rusty sword.
>drop blade
Dropped.
>drop dog
Dropped.
```

The player can use the name at once, but the source can't, since code only knows what is declared in it. Keep the thing in a variable, a property or a list, or look for it with `all instances of dog`. `@rename(thing, name)` changes the name of one that exists already, and a third argument says whether it is proper.

### Property routines

Braces keep code for later, so a property set to a packet is worked out each time it is read. `it` is the thing it was read from, even when the routine came from the kind.

```cas
animal is a kind of item
animal's noise is "a grunt"
animal's hunger is 2
animal's meals is 1
animal's appetite is {its hunger * its meals}
animal's greeting is {"[it] makes [its noise]."}
dog is a kind of animal
dog's noise is "a bark"
Rex is a dog
Rex's meals is 3

say Rex's appetite
say Rex's greeting
```
```says
6
Rex makes a bark.
```

The greeting is the animal's, and the noise in it is the dog's: whatever a routine reads through `it` can be overridden separately.

Reading another thing's routine makes that thing `it` while it runs. In a longer routine, keep hold of the first one with `let me be it`.

To override a routine, set the property on the kind or the thing. There is no `super`. Naming the parent, as in `animal's greeting`, does run its routine, but with the kind `animal` as `it`. To use the parent's version, write it as a phrase and call that:

```cas
animal is a kind of item
def at b1: plain greeting of (x) = "[x] looks up"
animal's greeting is {plain greeting of it}
dog is a kind of animal
dog's greeting is {"[plain greeting of it] and wags"}
Rex is a dog
Tom is an animal

say Tom's greeting
say Rex's greeting
```
```says
Tom looks up
Rex looks up and wags
```

A property routine takes no arguments. When you need some, write a phrase that takes them, and have it read properties for whatever differs between kinds. When the arguments themselves decide what happens, use an action.

### Actions as methods

```cas
animal is a kind of item
dog is a kind of animal
Rex is a dog in the den
Tom is an animal in the den

feeding is an action of person
when someone feeds, refuse player "It isn't hungry."
when someone feeds an animal, say "It eats." instead
when someone feeds a dog, say "It wags."
when someone feeds Rex, say "Rex drools."
when typing "feed [x: visible]", player.feed x
```
```play
>feed rex
Rex drools.
It wags.
It eats.
>feed tom
It eats.
>feed me
It isn't hungry.
```

Every rule whose condition is true runs, the closest first. One that ends in `instead` takes the place of all those less close. So calling the parent's version is what happens unless you say otherwise, and `instead` is the override.

A few things this can do that methods in most languages can't:

* A rule can be chosen by the performer, by both nouns, and by anything else that is so: `when a dog digs`, `when putting the coal in a container`, `when feeding Rex and Rex is asleep`.
* A rule for a kind can be written anywhere, including in another file, long after the kind.
* A rule can be about a stage: `when trying to`, `when`, `when someone has` and `when failing to`. Refuse in the first, change things in the second, and report in the third.

In the last two stages the order is the other way round, so that what a story adds is said after what the library says.

An action belongs to a kind of performer, which can be any kind.

```cas
machine is a kind of entity
The mill is a machine in the den
The grain is an item in the den
grinding is an action of machine
when a machine grinds, say "[the actor] grinds [the noun]."
when something tries to grind and the mill's jammed, refuse "It's jammed."
the mill's jammed is false
when typing "start", the mill grinds the grain
when typing "jam", the mill's jammed is true
```
```play
>start
The mill grinds the grain.
>jam
>start
It's jammed.
```

There are two ways to perform one. `the mill grinds the grain` reads well, and is checked when the story is compiled. `mill.grind grain` works out the action's name as it runs, so a misspelling is only found then.

An action gives nothing back. For an answer that depends on several things at once, let the rules set a variable, and wrap the action in a phrase. Every rule but the most general ends in `instead` here, so that only one sets it.

```cas
ghost is a kind of person
Marley is a ghost in the den
Bob is a person in the den
The poker is an item in the den
The silver knife is an item in the den

harm starts at 0
striking is an action of person
when someone strikes, harm is 2
when someone strikes a ghost, harm is 0 instead
when someone strikes a ghost with the silver knife, harm is 5 instead

def at b1: harm to (victim) from (weapon) {
	the player strikes victim with weapon
	harm
}
when typing "test", say [harm to Bob from poker, harm to Marley from poker, harm to Marley from silver knife]
```
```play
>test
2, 0, and 5
```

## Routines

### Phrases

`def` makes a phrase, and its holes are its arguments. The body is one phrase after `=`, or a block, whose last line is what it gives back.

```cas
def shout (words) = say "[words]!"
def at b1: sign of (n) {
	if n < 0 {
		"minus"
	} else if n is 0 {
		"zero"
	} else {
		"plus"
	}
}
def at b-1: (x) to the power (n) {
	let result be 1
	repeat n times, result is result * x
	result
}
def at b1: factorial (n) = if n < 2 {1} else {n * factorial (n - 1)}

shout "Hi"
say sign of (-3)
say 2 * 3 to the power 2
say factorial 5
```
```says
Hi!
minus
18
120
```

The words can go anywhere, and the same words with different holes are different phrases. `at` says how tightly it groups:

* leave it out for a phrase that does something
* `b1` for one that gives a value, so that `double 4 + 1` is 9
* `b-1`, `c`, `d` and so on for an operator, by what it should group before
* `e` for a condition

A hole at the edge of a phrase takes only what groups tighter than the phrase itself, so anything bigger needs brackets, as `(-3)` and `(n - 1)` do. If you see "I can't read this at the end", try brackets first.

`def` works only at the top level of a file, and can come after the lines that use it.

### What a hole can take

A hole with no kind takes a value, worked out before the body runs. The others are how a phrase does more than a function could:

* `(where: place)` takes a variable or property itself, so the routine can change it.
* `(test: condition)` reads what is there as a question, so that `is` asks.
* `(body: tail)` takes a comma and a phrase, or a block.
* `(body: code)`, `(test: unrun condition)`: `code` and `unrun` hand it over without running it.
* `(item: fresh)` takes a new name, and `knowing item` on a later hole lets the code there use it.
* `(which: property)` takes a property's name.
* `(words: word)`, `rest`, `raw` and `digits` take text.
* `(speed: speeds)` takes anything in a group of your own.

```cas
def double up (where: place) = @set(where, @get(where) * 2)
gold starts at 5
double up gold
say gold

def in speeds: slowly = 1
def in speeds: at full speed = 10
def at b1: distance walked (speed: speeds) = speed * 3
say distance walked slowly
say distance walked at full speed

item's weight is 1
The anvil is an item
the anvil's weight is 90
The pin is an item
def at b1: most (which: property) in (items) = last of @sort(items, each of items as one, @get(@reference(one, which)))
say most weight in [anvil, pin]
```
```says
10
3
30
anvil
```

A hole that holds a property can't follow `'s`, or be passed to `sorted by`. `@get(@reference(one, which))` reads it, and `@set` in place of `@get`, with a value, changes it.

A hole can also have a guard, as in `(n: number) provided n mod 2 is 0`. In what the player types, a guard can ask anything. In source it only works on what can't change, such as a number written there, so it can't choose a routine by the kind of a thing. Use an action for that.

### Conditions

A phrase in the group `condition` can be asked wherever `if`, `while`, `when` or `where` can.

```cas
item's weight is 1
The anvil is an item
the anvil's weight is 90
The pin is an item
def in condition at e: (x: phrase) is heavy = whether x's weight > 10
def in condition at e: (x: phrase) outweighs (y: phrase) = whether x's weight > y's weight

if anvil is heavy, say "It is."
if not pin is heavy, say "It isn't."
if anvil outweighs pin, say "It does."
say all instances of item where it is heavy
```
```says
It is.
It isn't.
It does.
anvil
```

`whether` turns a condition into a value. `is not heavy` isn't made for you: say `not pin is heavy`, or define it too.

Rules see through these, so a rule about `the noun is heavy` is closer than one without it.

### Control words

`if` and `for each` are ordinary phrases in `kernel.cai`, and you can make your own the same way. `@packet(body)` is the code itself, where naming `body` runs it.

```cas
def repeat (body: tail) until (test: unrun condition) {
	body
	while not test, body
}
n starts at 0
repeat {
	n += 1
} until n > 3
say n

def for every other (item: fresh) in (items) (body: tail knowing item) {
	let wanted be false
	for each one in items {
		wanted is (whether not wanted)
		if wanted, @map([one], item, @packet(body))
	}
}
for every other x in ["a", "b", "c"], say x
```
```says
4
a
c
```

`@map(list, name, packet)` runs a packet with a name standing for each item.

### Leaving early

`stop` is not `return` or `break`. It ends everything that is going on, as far out as the action being performed, or the whole turn if there is none, and then `each turn` doesn't run either. That is what `refuse` uses. `@attempt` is what holds it in, and is false if something stopped:

```cas
def count to three {
	for each n in 1 to 5 {
		say n
		if n is 3, stop
	}
}
when typing "count" {
	if not @attempt({count to three}), say "It stopped."
	say "Done."
}
```
```play
>count
1
2
3
It stopped.
Done.
```

To leave a routine with an answer, arrange it as `if` and `else`.

### Packets as values

A packet can be put in a variable, a property or a list, and naming it runs it. That gives you hooks that can be swapped in play.

```cas
chore is a variable
chore is {say "You sweep."}
when typing "work" {
	chore
	chore is {say "You've done enough."}
}
```
```play
>work
You sweep.
>work
You've done enough.
```

A packet has no arguments, but it can be asked about something, which it calls `it`:

```cas
def at b1: (items) each through (action) = each of items as one, @about(one, @packet(action))
def at b1: apply (action) to (x) = @about(x, @packet(action))
say apply {it * it} to 7
say [1, 2, 3] each through {it * 10}
```
```says
49
10, 20, and 30
```

A packet remembers the holes and `let`s it was made among, so it is a closure. It is easy to pass in and hard to give back: a phrase that ends in a packet has it run as soon as the result is named. `starts as {...}` and `let f be {...}` run theirs too. To keep one, declare the variable, and then use `is`.

### Routines that answer something

These aren't called. They say when they run.

```cas
The lamp is an item in the den
lit is an adjective
ringing is an event
when ringing, say "Ding!"
when ringing and the lamp is lit, say "The lamp flickers."
when the lamp becomes lit, say "Shadows jump."
each turn if the lamp is lit, say "The lamp hisses."
when typing "ring", happen ringing
when typing "light", the lamp is lit
```
```play
>ring
Ding!
>light
Shadows jump.
The lamp hisses.
>ring
Ding!
The lamp flickers.
The lamp hisses.
```

* An event is like an action with nobody doing it, and `happen` sets it off. Use `when` or `before` with one. A rule with `after` never runs, since only actions are remembered as done. `when` rules already go from the general to the particular.
* `becomes` runs straight after the change, whatever made it.
* `each turn` runs after each command.
* `when typing` answers the player. Its holes take scopes, such as `visible` and `held`, and groups of yours.

A scope is a routine that gives a list of things a hole may name:

```cas
The apple is an item in the den
The brick is an item in the den
the apple is edible
def scope snacks = everything in player's location where it is edible
when typing "nibble [x: snacks]", say "You nibble [the x]."
```
```play
>nibble apple
You nibble the apple.
>nibble brick
You can't see any such thing.
```

### Changing the library

`replace def` with the same head changes a phrase for everything that uses it, the library included. `Open Standard Library` in Intfic shows them all. For what an action does, write a rule instead: it is safer, and can be about one thing.

```cas
replace def complaint for (scope) = "No such luck."
```
```play
>take moon
No such luck.
```

### Host calls

`@name(...)` asks the VM directly. Most have a phrase that reads better, and `kernel.cai` and `world.cai` show which. These have none, or do more than theirs:

* `@get(place)`, `@set(place, value)`, `@reference(thing, property)`
* `@packet(hole)`: what a hole holds, without running it
* `@about(x, packet)`: run a packet with `x` as `it`
* `@attempt(packet)`: hold in a `stop`
* `@fail(text)`: stop with an error
* `@sort(items, keys)`: sort one list by another
* `@concat(...)`: join texts

## Which to use

* It works something out: a phrase at `b1`.
* It works something out from one thing, and kinds differ: a property routine.
* It does something, and nothing needs to interfere: a phrase.
* It does something, and it should be possible to refuse it, override it or react to it: an action.
* It should happen because something else did: a rule, `becomes`, or an event.
* It takes a block, a question or a new name: a phrase with a `tail`, `condition` or `fresh` hole.
