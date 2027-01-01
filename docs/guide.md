# Guide

How to write things in CalmAdventure. Read `start.md` first, which makes a small game. `design.md` is the reference.

Each example is a whole story once it has these three lines above it:

```
use stdlib.cai
The den is a room
play begins here
```

`tests/guide.rs` runs them all and checks what they say. In the examples of play, the lines that start with `>` are typed.

## Statements and expressions

Code on a line of its own is a statement, and it makes something happen. Code anywhere else, such as after `if`, is an expression, and it has a value. The same words can be either: `the lamp is lit` makes the lamp lit as a statement, and is true or false as an expression.

```cas
The lamp is an item
lit is an adjective

the lamp is lit
if the lamp is lit, say "It's on."
the lamp is not lit
if the lamp is not lit, say "It's off."
```
```says
It's on.
It's off.
```

There is only one `is`, and only one `is lit`. Where you write it decides which it does. For a value, `=` is another way to write `is`: `gold = 5` sets it as a statement, and tests it after `if`.

At the top level, `gold is 5` also declares `gold` if nothing else has that name. Inside code, a name you haven't declared is an error.

These can be both statements and expressions:

* what a variable or property is: `gold is 5`, `the lamp's weight is 3`
* where something is: `the lamp is in the den`, `Bob has the lamp`
* what something is: `the lamp is lit`, `Rex is a dog`
* any of those joined with `and`, or with `not`

Some can only be expressions, because it isn't clear what would make them true: `gold > 5`, `gold is 1 or gold is 2`, `the lamp is visible`. On a line of their own, these are errors.

Some can only be statements, because they do something and have no value: `say "Hello"`, `move the lamp to the den`. In an `if`, these are errors too.
An action can be both. As a statement, `the guard takes the lamp` makes the guard do it. In `if the guard takes the lamp`, it is true if that is happening now.

`is` comes before `and`. To store the value of a longer condition, put it in brackets:

```cas
gold is 5
rich is a bool
rich is (gold > 3 and gold is not 100)
if rich, say "Rich."
```
```says
Rich.
```

## Routines

`def` makes a routine. The words are yours, and each name in brackets is a hole, to be filled with a value. Writing `shout "hello"` deploys it, with `words` filled by `"hello"`. A routine can return a value, as `twice` does here.

```cas
def shout (words) = say "[words]!"
def twice (n) = n * 2
def sign of (n) {
	if n < 0 {
		"minus"
	} elif n is 0 {
		"zero"
	} else {
		"plus"
	}
}

shout "Hi"
say twice 5 - 1
say sign of -3
```
```says
Hi!
9
minus
```

The body is one piece of code after `=`, or lines in braces. If the routine is used as an expression, the value of the last line is what it returns.

An `if` can have any number of `elif`s, and an `else`. Each can go on the same line as what is before it, as above, or begin a line of its own. `else if` means the same as `elif`.

A routine takes as little as it can: `twice 5 - 1` is `(twice 5) - 1`. Use brackets to give it more, as in `twice (5 - 1)`.

`let` names something for the rest of the lines in the same braces, and it can be changed:

```cas
def factorial (n) {
	let result be 1
	for each i in 1 to n, result is result * i
	result
}
say factorial 5
```
```says
120
```

A `def` usually goes at the top level of a file, and can come after the lines that use it. One in a block [takes effect when the block runs](#new-grammar-during-play). Two at the top level can't have the same heading. To change one of the library's, see [Changing the library](#changing-the-library).

### Facts of your own

A routine with `is` in it can be used wherever `is` can.

```cas
item's weight is 1
The anvil is an item in the den
the anvil's weight is 90
The pin is an item in the den
def (x) is heavy = x's weight > 10
def (x) outweighs (y) = x's weight > y's weight

if the anvil is heavy, say 1
if the pin is not heavy, say 2
if a heavy item is in the den, say 3
if the anvil outweighs the pin, say 4
say all heavy items
when the pin becomes heavy, say "It sinks into the floor."
when typing "soak", the pin's weight is 11
```
```play
>soak
It sinks into the floor.
```

If every fact in the body can be a statement, so can the routine. Then using it as one makes them all true:

```cas
The safe is a container
def (x) is secure = x is locked and x is not open
the safe is open
the safe is secure
if the safe is open, say "Open."
if the safe is locked, say "Locked."
```
```says
Locked.
```

### Versions

A routine can have a version for `when` something is so.

```cas
dog is a subclass of item
puppy is a subclass of dog
Rex is a dog
Spot is a puppy
The stone is an item

def noise of (x) = "nothing"
def noise of (x) when x is a dog = "a bark"
def noise of (x) when x is a puppy = "a yip"

say noise of the stone
say noise of Rex
say noise of Spot
```
```says
nothing
a bark
a yip
```

In an expression, only the closest version runs, and its value is returned. Spot is a dog too, but every puppy is a dog, so the one about puppies is closer. If neither of two is closer, it is the newer one.

In a statement, every version that fits runs, from the most general to the closest. `instead` leaves out the more general ones. It goes at the end, as it does in a rule, or straight after the condition.

```cas
dog is a subclass of item
Rex is a dog
Fang is a dog
def greet (x) = say "You wave at [the x]."
def greet (x) when x is a dog = say "[the x] wags."
def greet (x) when x is Fang = say "You'd rather not." instead

greet Rex
greet Fang
```
```says
You wave at Rex.
Rex wags.
You'd rather not.
```

Versions can be anywhere, in any file, and in any order.

## Objects

An object is anything with a name and properties: a lamp, a room, a person.

### Classes

```cas
animal is a subclass of item
animal's legs is 4
dog is a subclass of animal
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

A property is looked for on the object, then on its class, then on that class's parent. Nothing is copied when an object is made, so changing the class changes everything that hasn't a value of its own. A property nobody has set is `nothing`.

`the legs of Rex` and `Rex.legs` are other ways to write `Rex's legs`. The first gives way to a routine with the same words, such as `count of`, and is only for a property that something else has declared. `Rex's legs is 4` declares one, but `the legs of Rex is 4` would make a variable. As for the dot, `Tom.wild` is true if Tom is wild. If the word is also an action, it is the action: `box.open` makes the box open something, so to test whether it is open, write `if the box is open`.

A routine can go between whoever has a property and its name. `Rex's lowercase name` is `lowercase (Rex's name)`:

```cas
Rex is an item
The Red Ball is an item
def shouted (x) = "[x]!"

say Rex's shouted uppercase name
say all items whose lowercase name is "red ball"
say [Rex, Red Ball] sorted by lowercase name
```
```says
REX!
Red Ball
Red Ball and Rex
```

This works for any routine that is some words and then one hole, your own included, and for several in a row. They can go after `its`, `whose`, `each item's` and `sorted by` too, and after a dot: `Rex.lowercase name`. You can't set a property this way.

A class has one parent, or none if it `is a class`. For something that cuts across classes, use an adjective, which any object can have.

```cas
animal is a subclass of item
dog is a subclass of animal
wild is an adjective
Rex is a dog
Tom is an animal
Tom is wild

if Rex is an animal, say "Rex is an animal."
if Tom is not a dog, say "Tom is no dog."
say all animals
say all wild animals
```
```says
Rex is an animal.
Tom is no dog.
Rex and Tom
Tom
```

### Properties of a class

Say which class a property or adjective belongs to, and giving it to anything else is a mistake:

```cas
card is a subclass of item
suit and rank are properties of cards
marked is an adjective of cards
The ace is a card
The mat is an item

the ace's suit is "spades"
the mat's suit is "hearts"
```
```fails
"suit" belongs to cards, and the mat isn't one
```

You can still read it for anything, and it is `nothing` or false for what isn't a card. That way `all marked items` works, though not every item is a card.

Leave out the `of` for one that anything can have. For one that two classes have, say it for each of them.

Classes can be called by their plurals, as here. The usual ones are worked out, such as people and boxes, and you can add your own:

```cas
octopus is a subclass of item
the plural of octopus is octopodes
Inky is an octopus
say all instances of octopodes
```
```says
Inky
```

The same line works for a noun that isn't a class, for use [in text](#numbers-in-text).

If something else in your story has the same name as a plural, such as a variable called `cards`, the name means that instead.

### Plural objects

Write `are`, `were`, `have` and `become` for `is`, `was`, `has` and `becomes` wherever they read better, in facts of your own too:

```cas
The guards are a person in the den
the guards's pronouns are plural
sleepy is an adjective
weight is a property
def (x) is heavy = x's weight > 100
the guards's weight is 160
if the guards are heavy and the guards are not sleepy, say "Clank."
when the guards become sleepy, say "[The guards nod] off."
when typing "sing", the guards are sleepy
```
```says
Clank.
```
```play
>sing
The guards nod off.
```

With a class, this is about the class and not each object in it. `coins are shiny` makes every coin shiny that hasn't a value of its own, but `if coins are shiny` doesn't look at the coins.

### Facts about several objects

`some`, `every`, `all` and `no` make one fact about any number of objects. So does joining up to four names with `and`, if the verb is `are`:

```cas
gem is a subclass of item
lit is an adjective
The ruby is a gem in the den
The opal is a gem in the den
the ruby is lit

if some gem is lit, say "Some are."
if every gem in the den is lit, say "All are."
if no gem is lit, say "None are."
if there is a lit gem, say "There's one."
if the ruby and the opal are lit, say "Both are."

every gem is lit
if all gems are lit, say "Now they all are."
the ruby and the opal are not lit
if no gem is lit, say "Now none are."
```
```says
Some are.
There's one.
Now they all are.
Now none are.
```

As a statement, `every`, `each`, `all` and joined names make the fact true of each object, or false with `not`. `no` and `there is` can only be tested. If there aren't any such objects, a fact about every one of them is true.

`every gem is not lit` is about each gem too, so it means that none are. For the other meaning, write `not every gem is lit`.

An object by itself isn't true or false, so testing one is an error. `if the ruby or the opal is lit` is one, as its first half is only `the ruby`. Write `if the ruby is lit or the opal is lit`. To test whether a variable holds an object, write `if keeper exists`.

After `is`, there can be several values to choose from: `if gold is 5 or 3`, `if Bob's location is the den or the attic`, `if gold is not 1 or 2 or 3`. There can't be commas between them, as a comma is where an `if` ends. Each has to be plainly a value: a number, some text, an object or a list. A variable could hold true or false, so `gold is 5 or silver` is two conditions, `gold is 5` and `silver`. Write `gold is 5 or gold is silver` for that.

People are items, and so is the player. `every item in the den is lit` lights them as well, if they are there.

### Choosing from a list

`where` keeps the items of a list that a condition is true of. The condition is about each item, so there is no need to say what is flipped, or whose worth it is:

```cas
card is a subclass of item
flipped is an adjective of cards
worth is a property of cards
The ace is a card in the den
The ten is a card in the den
The king is a card in the den
the ace is flipped
the ace's worth is 1
the ten's worth is 10
the king's worth is 13

say contents of the den where flipped
say cards that are not flipped
say cards that are flipped or worth > 10
say cards whose worth > 3 and worth < 12
say count of all flipped cards
say [1, 5, 9] where it > 3
```
```says
ace
ten and king
ace and king
ten
1
5 and 9
```

A class there means everything of that class. `that are`, `whose` and `for which` do the same as `where`; use whichever reads best. `it` is the item, for when there is nothing else to call it, as with numbers.

`for which` is the one for a condition that begins with something else, such as a routine of your own that is about `it`:

```cas
gate is a subclass of item
matching is a property of gates
The iron key is an item in the den
The bone key is an item in the attic
The attic is a room
The north gate is a gate in the den
The south gate is a gate in the den
north gate's matching is the iron key
south gate's matching is the bone key
def at comparison: (x) holds the key = its matching is in x

say all gates for which the den holds the key
if there is a gate for which the attic holds the key and the den is a room, say "There is."
```
```says
north gate
There is.
```

An `and` goes on with the condition if what comes after it is about the item too. The den being a room has nothing to do with any gate, so that is a second thing for the `if` to test. To put something like that in a condition all the same, put the whole condition in brackets.

After `count of`, `first of`, `last of`, `random item of`, and the likes of `total worth of`, a class can be described without `all`: `count of flipped cards`, `total worth of cards in the den`. What comes after is done to the result, so `count of flipped cards + 1` is one more than there are. The first four can also have any list there with a condition: `count of L where it > 3`.

Something random in a condition is picked once for the whole list, so `cards whose worth > a random card's worth` compares them all with the same card. For a new one each time, put it in braces: `cards whose worth > {a random number from 1 to 13}`.

A condition goes on as far as it makes sense. An adjective can't be more or less than anything, and nor can a comparison, so `count of cards where flipped > 2` and `count of cards where worth > 3 > 2` both compare the count with 2. Arithmetic does make sense there: `count of cards where worth > 3 + 1` is about cards worth more than 4. For one more than the count, write `(count of cards where worth > 3) + 1`.

To have a routine of your own take a list with a condition, define it at the level `gathering`. It then doesn't need brackets round the list, but does need them round itself in `L without (average of M)`:

```cas
def at gathering: average of (items) = total of items / count of items
say average of [1, 5, 9] where it > 3
say average of [1, 5, 9] + 1
```
```says
7
6
```

### Making one value from a list

`reduce` goes through a list, making a new value from the one so far and the next item. Name both after `as`. The value after `from` is the one to begin with, and is the result for an empty list:

```cas
say reduce [1, 5, 9] from 0 as sum and n, sum + n
say reduce ["a", "b", "c"] from "" as so far and letter, "[letter][so far]"
say reduce [] from 7 as most and n, larger of most and n
```
```says
15
Cba
7
```

### Going through a list

`for each` takes a description of what you want, and then a name for it in brackets:

```cas
dog is a subclass of item
big is an adjective
The kennel is a container in the den
Rex is a dog in the kennel
Spot is a dog in the kennel
Fido is a dog in the den
The bone is an item in the kennel
Rex is big

for each dog in the kennel (x), say "[x] wags."
for each big dog, say "[it] barks."
say all dogs in the kennel
for each x in the kennel, say x
for each n in 1 to 2, say n
```
```says
Rex wags.
Spot wags.
Rex barks.
Rex and Spot
Rex
Spot
bone
1
2
```

Without a name, each is `it`. `every` means the same as `each`.

As a value, `all dogs`, `each dog` and `every dog` are the same list. `some dogs` is too, except that it's a mistake if there are none. `a random dog` is one of them. Any of these can have any condition: `some dogs in the kennel`, `each dog that is asleep`, `a random dog in the kennel whose age > 3 and asleep`. The condition comes first, so that last one is picked from the dogs that fit.

There are a few more ways to say which:

```cas
lamp is a subclass of item
vase is a subclass of item
lit is an adjective
worth is a property of items
The attic is a room
The brass lamp is a lamp in the den
The tin lamp is a lamp in the den
The old lamp is a lamp in the attic
The blue vase is a vase in the den
brass lamp is lit
brass lamp's worth is 5
tin lamp's worth is 2
old lamp's worth is 3
blue vase's worth is 10
L is a list
L is [3, 1, 2]

say all lamps and vases in the den
say all lit lamps and vases
say all lamps with worth 5
say all items in the den with the highest worth
say the lamp in the attic
if there are lit lamps, say "There are."
say all of L where it > 1
```
```says
brass lamp, tin lamp, and blue vase
brass lamp and blue vase
brass lamp
blue vase
old lamp
There are.
3 and 2
```

There can be more than one place, or something else after it: `all lamps in the den or the attic`, `all lamps in the den and lit`. To leave some out, use `except the brass lamp` or `not in the den`. `the first lamp in the den` and `the last lamp` are what they sound like, and `each lamp's worth is 3` is about the worth of every lamp.

A number says how many: `2 random lamps` are two different ones, and it's a mistake if there aren't that many. `there are 3 lamps` is true if there are exactly three, and `at least`, `at most`, `more than` and `fewer than` can go before the number. `move all lamps in the den to the attic` moves each of them.

An adjective is only about the word it is with, so `lit lamps and vases` has every vase. What comes after them is about them all. `the lamp in the attic` means that there is only one, so it's a mistake if there are more, or none.

To do something to what you've described, such as with `'s` or a dot, put it in brackets: `(the lamp in the attic)'s worth`, `(a random gate for which Bob holds the key).open = true`.

If what follows `for each` isn't a class, it is a new name, and you get everything in the list. An object after `in` stands for what is in it.

`in the kennel` is what is straight inside it. `within the kennel` is also what is inside those objects, however deep it is, and whether or not anyone could see it: a coin in a shut box in the kennel is within the kennel. For what the player can see, use `everything visible`, or `if the coin is visible`. Both can be tested of one object, as in `if Rex is within the den`, but only `in` can be made true.

When you say that something is in one place, only what is in that place is looked at, so `dogs that are in the kennel` is quick even if there are a thousand dogs elsewhere. They come in the order they are in there, which in play is the latest to arrive first. The same goes for `some dog in the kennel`, `every dog in the kennel`, `no dog in the kennel` and `a random dog in the kennel`. For another order, use `sorted by`.

After `in`, a class stands for every object of that class, so `all dogs in containers` are those straight inside any container.

### Making objects in play

```cas
coin is a subclass of item
coin's worth is 1
coin's year is 0
def initialize (x) when x is a coin = its year is a random number from 1900 to 1999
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

`initialize` is a routine that the library runs for each object, when play begins or when the object is made. Add a version for the ones you care about. It is a routine like any other, so one for a subclass of coin adds to the one for coins.

A new object has its class's name unless you give it one. `name` is a property, and so is `article`, which is `""` for a name that takes none.

```cas
dog is a subclass of item
sword is a subclass of item
when typing "forge" {
	let s be a new sword with name "rusty sword"
	s is also called "blade"
	move s to player
	say "You forge [a s]."
}
when typing "adopt [words: rest]" {
	let d be a new dog with name words and article ""
	move d to player
	say "You adopt [the d]."
}
```
```play
>forge
You forge a rusty sword.
>adopt Old Yeller
You adopt Old Yeller.
>drop blade
Dropped.
```

The player can use the name at once, but the source can't, since code only knows what is declared in it. Keep the object in a variable, a property or a list.

A person who is given a name needs no `article ""`, since the class already has it: `a new person with name "Ada"` is Ada.

### Changing names

Any object's name can be changed. The source goes on using the one it was declared with:

```cas
The sword is an item in the den
when typing "curse" {
	the sword's name is "blade of doom"
	say "It is now [the sword]."
}
```
```play
>curse
It is now the blade of doom.
>take blade
Taken.
```

Source needs an object's whole name. For a shorter one, say what else it is called:

```cas
The large bedroom is a room
the large bedroom is also called "bedroom"
The bed is an item in the bedroom
say bed's location
```
```says
large bedroom
```

The player can type that too. If something else is declared with the same name, the source means that instead, and it can't use a name that two objects are also called.

### Relations

A relation is a property that holds other objects, and that can be used from either end. Say how many there can be at each:

```cas
owner relates many items to one person, with inverse belongings
friends relates many people to many people, undirected
spouse relates one person to one person, undirected
The king is a person
The crown is an item
The ring is an item
crown's owner is king
ring's owner is king
say king's belongings
ring's owner is nothing
say king's belongings

Ann is a person
Bob is a person
Bob's friends contains Ann
say Ann's friends
Ann's spouse is Bob
king's spouse is Ann
if Bob's spouse is nothing, say "Poor Bob."
```
```says
crown and ring
crown
Bob
Poor Bob.
```

An end that can have one is an object, or nothing. An end that can have many is a list. You can change either, and the other follows. Giving something a second where there is only room for one takes the first away.

* `with inverse belongings` names the other end. Leave it out if you'll only use one.
* `undirected` is for a relation that is the same from both ends, so there is one name for both. The rest are directed, and you can say so.
* `without loops`, which goes last, is for one that can't lead back to where it began. The box can't be in the bag if the bag is in the box.

Where objects are is a relation too: `location relates many entities to one entity, with inverse contents, without loops`.

To give one verbs, say what they mean. They can be used in statements as well as in expressions:

```cas
using relates many people to many items, with inverse users
to use and to be using mean using
liking relates many people to many people
to like, to be fond of and to look up to mean liking
Ann is a person
Bob is a person
The spoon is an item

Bob is using the spoon
if Bob uses the spoon, say "Clink."
if someone uses the spoon and Ann doesn't use anything, say "Ann waits."
Bob doesn't use the spoon
if Bob isn't using the spoon, say "Quiet."

Ann looks up to Bob
if Ann likes Bob and Bob does not like Ann, say "Oh dear."
```
```says
Clink.
Ann waits.
Quiet.
Oh dear.
```

* The verb goes from the object with the property to what the property holds. For one that goes the other way, use the inverse: with `owner relates many items to one person, with inverse belongings`, write `to own means belongings`.
* Write what the relation is above the line that gives it verbs. The verbs themselves can be used anywhere in the file.
* A verb can have only one meaning, and can't be an action's, as `take` is.
* It can't be a word that the library puts between two objects, such as `on`, `with` or `and`. `to on means` is an insane request, and the error says so. More words make it fine: `to be keen on`, `to sit on`.
* Each verb has a plural too, for an object whose pronouns are plural: `the guards use the ring`, `the guards aren't using the ring`.

Alone after `when`, a verb is about the moment it comes true:

```cas
using relates many people to many items, with inverse users
to use and to be using mean using
Bob is a person in the den
The spoon is an item in the den
when Bob uses the spoon, say "Clink."
when someone (called x) doesn't use the spoon, say "[The x] puts the spoon down."
when waiting and Bob is using the spoon, say "Slurp."
when typing "feed", Bob uses the spoon
when typing "stop", Bob doesn't use the spoon
```
```play
>feed
Clink.
>wait
Slurp.
Time passes.
>stop
Bob puts the spoon down.
```

With anything else beside it, as in the third rule, it is only something that has to be so, and the rule needs an action or event as well. To check more at the moment itself, put an `if` in the rule. One end can be a description, but not both.

### Links and paths

A link can carry a value. It is for what is true of the link, and not of the objects at either end, such as how long a road is:

```cas
city is a subclass of entity
roads relates many cities to many cities, undirected
Leeds is a city
York is a city
Hull is a city
Leeds's roads is [York, Hull]
Hull's roads contains York
the link from Leeds to York by roads is 25
the link from Hull to York by roads is 38
the link from Leeds to Hull by roads is 90

say the path from Leeds to Hull by roads
say the distance from Leeds to Hull by roads
```
```says
York and Hull
63
```

A link that carries nothing is `nothing`, and what one carries goes when the link does. An undirected link carries the same value both ways.

A path is the cheapest way there is, as a list of the objects along it without the first. It and the distance are `nothing` if there is no way, which you can test for with `if there is a path from Leeds to Hull by roads`, or `no path`. To follow any of several relations, give a list: `by [roads, rivers]`.

A link costs the number it carries, or 1. To have it cost something else, write a version of the routine that says so. `nothing` means that there is no way along it, and a cost can't be less than 0. `who` is whoever comes after `for`, if anyone does:

```cas
city is a subclass of entity
roads relates many cities to many cities, undirected
Leeds is a city
York is a city
Hull is a city
Leeds's roads is [York, Hull]
Hull's roads contains York
the link from Leeds to Hull by roads is 90
The tortoise is a person
def cost of (how) from (here) to (there) for (who) when who is the tortoise and there is York = nothing
say the path from Leeds to Hull by roads
say the path from Leeds to Hull by roads for the tortoise
```
```says
York and Hull
Hull
```

### Doors and routes

A direction is a relation between rooms. `The study is north of the hall` links them both ways, and `the way north from the hall is the study` one way.

A door is carried by the links between two rooms. It is in neither room, and can be seen from both. Say which way the rooms are from each other, and then where the door is, or do both at once with `through`:

```cas
The hall is a room
The study is a room
The study is north of the hall
The oak door is a door between the hall and the study
The cellar is a room
The trapdoor is a door
The cellar is down of the hall through the trapdoor
say doors of the hall
```
```says
oak door and trapdoor
```

Doors start closed, and can be opened and closed. The player can't go through a closed one. To lock one, make it `lockable` and `locked`, and give it a `matching key`.

A path between rooms needs no `by`. The route is the same, but as the directions to go in:

```cas
The hall is a room
The study is a room
The study is north of the hall
The cellar is a room
The cellar is down of the hall
The oak door is a door between the hall and the study
The guard is a person in the cellar
The iron key is a door-key in the hall
the oak door is lockable
the oak door is locked
the oak door's matching key is the iron key

say the route from the cellar to the hall
if there is no route from the cellar to the study for the guard, say "Locked."
move the iron key to the guard
say the route from the cellar to the study for the guard
```
```says
up
Locked.
up and north
```

A locked door stops whoever doesn't have its key, and one that is only closed stops nobody. `when there becomes a route from the hall to the study, ...` is a rule for when a way opens.

### Descriptions

`someone`, `a lit lamp` and `an item that is not heavy` are descriptions. Each can fit many objects, and doesn't name a particular one. You can use them in conditions:

```cas
lit is an adjective
The lamp is an item in the den
The cup is an item in the den
The box is a container in the den
the lamp is lit

if a lit item is in the den, say 1
if something that is lit is in the box, say 2
if the den has a container, say 3
if the lamp is a lit item, say 4
```
```says
1
3
4
```

`random` picks one, which can be used in a statement: `someone random takes a random treasure`. It's a mistake if nothing fits.

What can follow the class: an adjective, `that is ...`, `which is ...` or `who is ...`, `whose worth > 5`, `for which` and any condition, `with worth 5`, `in the den`, `other than Bob`, and `(called x)`, which names what was found.

These are how a rule says what it is about. A routine with `is` in its name is a condition you can use here too:

```cas
The lamp is an item in the den
The rug is an item in the den
def (x) is flammable = x is the lamp

burning is an action of person
before burning something which is not flammable, refuse "That won't catch."
when burning something, say "Whoosh."

player.burn rug
player.burn lamp
```
```says
That won't catch.
Whoosh.
```

## Text

Square brackets in a quote hold code, and the value it returns is printed there. They can also hold some special forms.

To print a square bracket or a quotation mark, put a backslash before it. `\\` is a backslash, and so is one before anything else.

```cas
say "The sign says \"Exit \[north\]\"."
```
```says
The sign says "Exit [north]".
```

This is for text that is said. The quote after `when typing` is a pattern, and can't have a quotation mark in it.

### Names

`[the x]` and `[a x]` print an object's name with an article, and `[the x's]` is for what belongs to it. The player is always `you`. An object declared with no article, as Bob is, never gets one: its `article` is `""`.

```cas
Some milk is an item in the den
The sun is an item in the den
the sun's article is "the"
The hour is an item in the den
Bob is a person in the den

say "You see [a milk], [a sun], [an hour] and [a Bob]."
say "[The Bob] has [the milk]. It isn't [the player's] milk."
```
```says
You see some milk, the sun, an hour and Bob.
Bob has the milk. It isn't your milk.
```

### Pronouns

Say whose pronouns are what, and then write *they* in the brackets, whoever it is about.

The five forms are `[they]`, `[them]`, `[their]`, `[theirs]` and `[themself]`. *They* is used because no two of its forms are the same, where *her* could be either of two.

`[they]` is whoever was last named in brackets, or the object itself in a description. `[Zed.they]` is always Zed.

We have deliberately put a mistake in this example, and it doesn't behave the way you might expect - it never says "xemself". Try to spot the problem.

```cas
Vox is a person in the den
Vox's pronouns are she
description "[They look] tired. [Their] hat is on the floor, and [they don't] seem to mind."
Zed is a person in the den
Zed's pronouns are ["xe", "xem", "xyr", "xyrs", "xemself"]

when typing "wave" {
	say "[The Vox] waves. You wave back at [them]."
	say "[Zed.they wave] too, at [Vox.them] and then at [themself]."
}
```
```play
>x vox
She looks tired. Her hat is on the floor, and she doesn't seem to mind.
>wave
Vox waves. You wave back at her.
Xe waves too, at her and then at herself.
```

`[Vox.them]` names Vox, so the `[themself]` after it is Vox as well. It should be `[Zed.themself]`.

Pronouns can be `it`, `he`, `she`, `they` or `plural`, which is for a group such as the guards. A person is `they` and anything else is `it` until you say otherwise.

The player can type `her`, `him`, `them` and `it`.

### Verbs

A verb in the brackets goes with the name or pronoun before it. This is how one line can do for the player and for everyone else:

```cas
The guard is a person in the den
bowing is an action of person
when someone has bowed, report "[The actor bows], and [they have] to hold on to [their] hat."
when typing "bow", player.bow
when typing "order", the guard bows
```
```play
>bow
You bow, and you have to hold on to your hat.
>order
The guard bows, and they have to hold on to their hat.
```

After a name, the verb can be as it is with *she* or with *they*, whichever reads better: `[The guards nod]` and `[The guards nods]` say the same. After a pronoun, write it as it is with *they*. That can be a contraction: `[they're]` is "she's", "they're" or "you're", and `[they've]`, `[they'll]` and `[they'd]` work too. It has to be in the present. Any word that can't be anything else is taken for a verb, so a mistyped name can end up in the text: `[the lamp colour]` says "the lamp colours". `report` says something only if the player did it or can see who did.

Only the first verb in the brackets changes. To give the same person another, begin the brackets with a comma, or with `and`, `but`, `or`, `nor` or `yet`:

```cas
Viv is a person in the den
Viv's pronouns are she
The guard is a person in the den
The lantern is an item in the den

offering is an action of person
when someone has offered, report "[The actor opens] [their] bag[, gets] [a lantern] from it[, and proffers] it to [the guard]."
when typing "offer", player.offer
when typing "ask viv", Viv offers
```
```play
>offer
You open your bag, get a lantern from it, and proffer it to the guard.
>ask viv
Viv opens her bag, gets a lantern from it, and proffers it to the guard.
```

The comma can go before any of the others, and `then` can go before the verb, as in `[, then gets]` and `[and then gets]`. This verb can be in either form too, whatever the last one went with. It is for whoever last had a verb in brackets, so naming the lantern on the way does no harm. A pronoun after it is about them again.

### Pronouns that come first

`[about the guard]` says nothing itself, but the pronouns after it are about the guard. Use it when the name comes later, or not at all:

```cas
The guard is a person in the den
when typing "wait here", say "[about the guard]As [they turn] round, [the guard sees] you."
```
```play
>wait here
As they turn round, the guard sees you.
```

### Numbers in text

Put `[s]` straight after a noun, and it is plural unless the last number in brackets was 1. `[is]`, `[was]`, `[has]` and `[does]` go with the number too, as do `[isn't]` and the rest:

```cas
the plural of cherub is cherubim

def tally (coins), (cherubs) {
	say "[coins] coin[s] [is] in the box[if coins is not 1]es[end if]."
	say "There [are for cherubs] [cherubs] cherub[s] here, and [cherubs] lady[s]."
}
tally 1, 1
tally 3, 2
```
```says
1 coin is in the box.
There is 1 cherub here, and 1 lady.
3 coins are in the boxes.
There are 2 cherubim here, and 2 ladies.
```

* `[s]` changes the whole word where it has to, so `person[s]` is "people". If it gets one wrong, give the plural yourself, as with `cherub`.
* The verbs can be written in either form or both: `[is]`, `[are]` and `[is/are]` are the same.
* `[s for x]` and `[is for x]` go with `x`. Use them if the number comes later, or if there is another in between: `[taken] of the [total] coin[s] [is for taken] gone`.
* Only a number in brackets counts, and only in the same text. Using `[s]` before there is one is a mistake.
* `[s]` is this even if you have a variable called `s`. Write `[(s)]` for the variable.

### Text that varies

```cas
The tap is an item in the den
description "[first time]You hadn't noticed it before. [only]The tap [one of]drips[or]drips again[or]is still dripping[stopping]."
```
```play
>x tap
You hadn't noticed it before. The tap drips.
>x tap
The tap drips again.
>x tap
The tap is still dripping.
>x tap
The tap is still dripping.
```

What goes at the end says how to choose:

* `[stopping]`: each in turn, then the last one from then on
* `[cycling]`: each in turn, then round again
* `[at random]`: any, but never the same one twice running
* `[purely at random]`: any
* `[in random order]`: all of them before any comes up again
* `[then at random]`: each in turn, then as `[at random]`
* `[sticky random]`: any, then that one from then on

Each `[one of]` in your source keeps its own place, and there can be more brackets inside the choices.

`[if]` is for text that depends on something. It takes any condition that `if` does, and has to have an `[end if]`. There can be any number of `[elif]`s, and an `[else]`:

```cas
gold is 5
purse is "You are [if gold > 3]rich[elif gold > 0]getting by[else]broke[end if]."

say purse
gold is 2
say purse
gold is 0
say purse
```
```says
You are rich.
You are getting by.
You are broke.
```

The condition is tested each time the text is said. In a description, `it` is what is being described: `"The lamp is [if it is lit]shining[else]dull[end if]."`

### Text as a value

A quote with brackets in it is a template. The code in the brackets runs each time it is said, and not when you write it, store it or pass it to a routine. `text of` runs it now, and gives text that won't change.

```cas
gold is 5
sign is "You have [gold] gold."
receipt is text of sign
def (x) shouted = "[x]!!!"

gold is 9
say sign shouted
say receipt
```
```says
You have 9 gold.!!!
You have 5 gold.
```

So a routine that wraps text works on a template without knowing it is one. If it uses it twice, the code runs twice.

A template can also have a blank to fill in. Write `it` there, and `filled with` fills it in:

```cas
plaque is "Here lies [it]. [one of]Sadly[or]Finally[stopping]."

say plaque filled with "Bob"
say plaque filled with "Ann"
```
```says
Here lies Bob. Sadly.
Here lies Ann. Finally.
```

The result is text that won't change, as from `text of`.

Nearly everything is said with `say`, so replacing it changes how the whole game talks:

```cas
drunk is false
replace def say (text) = @print-line(if drunk {"[text] *hic*"} else {text})
when typing "drink", drunk is true
when typing "sing", say "La la la."
```
```play
>sing
La la la.
>drink
>sing
La la la. *hic*
```

Setting a variable to a template that has the same variable in it, as in `sign is "[sign]!"`, makes one that contains itself, and saying it is an error. Use `sign is text of "[sign]!"`.

### Asking about a text

These are conditions about what a text says. A template is rendered first.

```cas
gold is 6
receipt is "You have [gold] coins."
if receipt is "You have 6 coins.", say "The same."
if receipt contains "6 coin", say "Six."
if receipt starts with "You" and receipt ends with ".", say "A sentence."
if receipt is not empty, say "Something."
unless receipt contains "you", say "No small you."
if lowercase receipt contains "you", say "But a you of some size."
```
```says
The same.
Six.
A sentence.
Something.
No small you.
But a you of some size.
```

Capitals matter in all of these. To ignore them, use `lowercase`, and write the other text in small letters. To ask whether a template comes to nothing, use `is empty`: `if receipt` by itself is true of any template.

### Changing what a text says

`characters of` takes a text apart into a list, and `joined by` puts a list together with something between each. In the middle, it is a list like any other. `split by` is the opposite of `joined by`: it makes a list of what is between the separators. `with ... as` puts one piece of text in place of another, wherever it is. There are also `uppercase`, `lowercase`, and `trimmed`, which takes the spaces off both ends.

```cas
def (text) backwards = characters of text reversed joined by ""

say "parrot" backwards
say "Yes, this is swell." with "s" as "sh"
say count of characters of "parrot"
say first of "hello there" split by " "
say "red, green, blue" split by ", " joined by " / "
say "([trimmed "  polly "])"
when typing "tell parrot [words: rest]", say "[uppercase words]! Squawk!"
```
```says
torrap
Yesh, thish ish shwell.
6
hello
red / green / blue
(polly)
```
```play
>tell parrot hello there
HELLO THERE! Squawk!
```

Capitals matter to `split by` and `with ... as`, as they do to `contains`. Two separators in a row have an empty text between them.

All of these render a template first, so the result is text that won't change.

The game makes the first letter of a sentence a capital as it is said, where it comes from brackets. That is too late for text you have taken apart, so put the result back in brackets:

```cas+
drunk is false
replace def say (text) = @print-line(if drunk {"[text with "s" as "sh"]"} else {text})
when typing "drink", drunk is true
The stool is an item in the den
when typing "sit", say "[the stool] is soft."
```
```play
>drink
>sit
The shtool ish shoft.
```

## Actions

An action is something a person or other object does. Unlike a routine, it can be tried, refused, noticed and remembered.

```cas
animal is a subclass of item
dog is a subclass of animal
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

The rules are chosen as versions are, except that the closest goes first. A rule can depend on who does it, on both nouns, and on anything else: `when a dog digs`, `when putting the coal in a container`, `when feeding Rex and Rex is asleep`.

A rule can be about four stages:

* `when trying to take the lamp`: before it happens. Refuse here if something is wrong.
* `when taking the lamp`: doing it.
* `when the player has taken the lamp`: it worked. Say so here.
* `when failing to take the lamp`: it was stopped.

In the last two, the closest goes last, so that what a story adds is said after what the library says.

For someone who is several, any of these can be plural: `the guards take the lamp`, `when the guards are taking the lamp`, `if the guards have taken the lamp`.

An action belongs to a class of performer, which can be any class.

```cas
machine is a subclass of entity
The mill is a machine in the den
The grain is an item in the den
jammed is an adjective
grinding is an action of machine
when a machine grinds, say "[the actor] grinds [the noun]."
when something tries to grind and the mill is jammed, refuse "It's jammed."
when typing "start", the mill grinds the grain
when typing "jam", the mill is jammed
```
```play
>start
The mill grinds the grain.
>jam
>start
It's jammed.
```

`mill.grind grain` is another way to write `the mill grinds the grain`.

Taking can be from something: a container, a supporter or a person. A rule about that is considered whatever is taken, and even if there turns out to be nothing:

```cas
Bob is a person in the den
when trying to take from Bob, refuse "Bob glares at you."
```
```play
>take all from bob
Bob glares at you.
```

### Actions for a class of your own

To change how a class does something, make a rule about it. With `instead`, yours takes the place of the library's rule at that stage. Without, yours runs first and then the library's does.

```cas
robot is a subclass of person
Dusty is a robot in the den
The lamp is an item in the den
The mat is an item in the den
The safe is an item in the den
the safe is fixed

when a robot takes {
	say "[The actor] vacuums up [the noun]."
	move noun to actor
} instead
when a robot tries to take the lamp, refuse "[The actor] is afraid of [the noun]."

when typing "robot, get [x: visible]", Dusty.take x
```
```play
>robot, get mat
Dusty vacuums up the mat.
>robot, get lamp
Dusty is afraid of the lamp.
```

Make it a subclass of `person`, not of `gen-actor`. Of the library's actions, a `gen-actor` can only go and win, and the rest are for a `person`.

### Whether it worked

With a dot, an action returns a value: true if it was done, and false if a rule stopped it while it was being tried or done.

```cas+
when typing "send robot for [x: visible]" {
	if Dusty.take x {
		say "Good robot!"
	} else {
		say "Nothing happens."
	}
}
```
```play
>send robot for mat
Dusty vacuums up the mat.
Good robot!
>send robot for safe
Nothing happens.
```

This does the action. `if Dusty takes the mat` doesn't: it tests whether that is happening now. So don't use the dot in the test of a rule, or it would be done each time the rule is considered.

An action can only return true or false, since many rules can run for one. To work something out, write a routine, which can have versions for a class.

## Other rules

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

* An event is like an action with nobody doing it. `happen` sets it off.
* `becomes` runs straight after the change, whatever made it.
* `each turn` runs after each command.
* `when typing` responds to a command.

A hole in `when typing` names a scope, which is a list of the objects the player can mean there. `held`, `visible`, `reachable`, `ground` and `directions` are in the library. Each is a routine called `scope` and the word, which returns the list, so you can define your own:

```cas
The apple is an item in the den
The brick is an item in the den
the apple is edible
def scope tasty = everything in player's location where it is edible
when typing "nibble [x: tasty]", say "You nibble [the x]."
```
```play
>nibble apple
You nibble the apple.
>nibble brick
You can't see any such thing.
```

With `each`, the player can name several objects, or type `all`. Write the body for one. It runs for each of them, with the object's name before what it prints:

```cas+
The pie is an item in the den
the pie is edible
when typing "sniff [x: each tasty]", say "Delicious."
```
```play
>sniff all
Apple: Delicious.
Pie: Delicious.
>sniff all but the apple
Pie: Delicious.
>sniff pie
Delicious.
```

If two commands fit what was typed, the one with more of it written out goes first, so `take lamp` goes before `take [item: ground]`. If they fit equally well, it is the newer one. Your game comes after the library, so `when typing "look"` is enough to have a `look` of your own.

The library's `take`, `drop`, `put` and `give` take several objects, and so does `take all from box`, which is only what is in the box. `all` is everything in the scope, unless there is a second scope for it with `all-` before the name: `def scope all-tasty` would be for this one. For `take`, it leaves out people, scenery and what is fixed.

## Code for later

Code in braces isn't run where it stands. It can be kept in a variable, a property or a list, and naming it runs it.

```cas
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

In a property, `it` is the object it was read from:

```cas
animal is a subclass of item
animal's hunger is 2
animal's meals is 1
animal's appetite is {its hunger * its meals}
Rex is an animal
Rex's meals is 3
say Rex's appetite
```
```says
6
```

`@with-it(x, code)` runs some code with `x` as `it`.

## Leaving early

`return` ends the routine it is written in, however many loops and blocks it is inside, and says what the routine gives:

```cas
def first over (n) in (items) {
	for each x in items {
		if x > n, return x
	}
	"none of them"
}
say first over 3 in [1, 5, 9]
say first over 30 in [1, 5, 9]
```
```says
5
none of them
```

The last line of a routine is what it gives anyway, so `return` is only for giving something sooner. By itself, it gives nothing. In a rule or a command, it ends only that one, and the action and any other rules go on:

```cas
The cup is an item in the den
The rag is an item in the den
after taking something {
	if noun is the cup, return
	say "It's not the cup."
}
```
```play
>take cup
Taken.
>take rag
Taken.
It's not the cup.
```

`stop` goes further. It ends everything that is going on, as far out as the action being performed, or the whole turn if there is none. That is what `refuse` uses. `@catch-stop` catches it, and is false if something stopped:

```cas
def count to three {
	for each n in 1 to 5 {
		say n
		if n is 3, stop
	}
}
when typing "count" {
	if not @catch-stop({count to three}), say "It stopped."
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

## Getting a line from the player

`ask` prints a question, waits for a line, and returns it as a text:

```cas
when typing "sign the book" {
  let name be ask "What name?"
  if name is "" {
    say "You think better of it."
  } else {
    say "You write [name] in careful letters."
  }
}
```
```play
>sign the book
What name?
>Viv
You write Viv in careful letters.
```

What it returns is text, even if it is "12". `number from` gives the number that is in a text, or nothing if that isn't what it is. Only digits will do, and not "twelve". Ask whether it `is nothing`, since 0 is false:

```cas
when typing "donate" {
  let amount be number from ask "How much?"
  if amount is nothing {
    say "That's not an amount."
  } else {
    say "You give [amount], and think about giving [amount * 2]."
  }
}
```
```play
>donate
How much?
>12
You give 12, and think about giving 24.
>donate
How much?
>plenty
That's not an amount.
```

`ask` is `@input()` with a question before it. The line isn't read as a command, so anything can be typed. It is all part of one turn, and `undo` afterwards goes back to before `sign the book`. The game can't be saved until the turn is over, so don't make a whole game out of `ask`: use commands, which can be.

## Sounds and music

These play files that are beside the story. They are heard in Intfic, but not in a console.

```cas
use stdlib.cai
the den is a room
play begins here
the bell is an item in the den
play music "den.ogg" at volume 60

when typing "ring bell" {
  play sound "bell.ogg"
  say "Ding."
}
when typing "stop that" {
  stop all sounds
  stop the music
  say "Silence."
}
```
```play
>ring bell
Ding.
>stop that
Silence.
```

Sounds play over each other, once each. There is one piece of music at a time, which goes round until there is another or `stop the music`. The volume is from 0 to 100, and is 100 if you don't say. A name can be a template, such as `play sound "step[a random number from 1 to 4].ogg"`, or have a folder in it: `"sounds/bell.ogg"`. The files can be MP3, WAV, FLAC, Ogg or Opus.

`play music` at the top level is for the beginning of the game. The music is part of the state of the game, so `undo` and `restore` go back to what was playing then.

The files aren't put in the `.cax`, so send them along with it.

## Games without rooms

`ministdlib.cai` is a smaller library, with everything that isn't about places. It has the language itself, objects, classes, actions, rules, `when typing`, numbers, `undo`, `restart`, `quit`, `save`, `restore` and `again`. It has no rooms, `location` or `contents`, and none of the usual actions, such as taking and looking.

```cas
use ministdlib.cai

total is 0
when typing "add [n: number]" {
  total += n
  say "[total] so far."
}
replace def complaint about (report) = "Try: add 5"
```
```play
>add 5
5 so far.
>add twenty one
26 so far.
>undo
Undone.
>add 1
6 so far.
>look
Try: add 5
```

`replace def` puts your own routine in place of one in the library, as the next section explains. These are there to be replaced:

* `introduction`: what is done and said as play begins, after the title
* `status line`: the line that is always in view
* `complaint about (report)`: what to say to a line that makes no sense

For what happens after each command, write an `each turn` rule. `game over is true` ends the game, though the player can still undo, and `player.win` and `player.lose` say so as well. `games/guess.cas` is a whole game made this way.

Objects and actions work as they do anywhere else. With no rooms to hide them, all objects are visible, so `[c: visible]` takes any of them:

```cas
use ministdlib.cai

card is a subclass of item
flipped is an adjective of cards
The red ace is a card
The black ace is a card

flipping is an action of person
when someone tries to flip and noun is flipped, refuse "[The noun is] face up already."
when someone flips, noun is flipped
when someone has flipped, report "You flip [the noun]."
when the player has flipped the black ace, say "Unlucky!"

when typing "flip [c: visible]", player.flip c
```
```play
>flip ace
Which do you mean, the red ace or the black ace?
>black
You flip the black ace.
Unlucky!
>flip it
The black ace is face up already.
```

## Changing the library

The library is made of routines too, and your game can have its own in place of any of them. The library shows the status line by calling a routine named `status line`, so changing what that says means changing the routine.

`def` always makes a new routine. Using it for one that is already there is an error, so that you can't change part of the library by accident:

```cas
def status line = "Score: 0"
```
```fails
"status line" is already defined at world.cai; write "replace def" to take its place
```

`replace def` says that you mean to. The old routine is gone, and everything that called it calls yours, the library included. It is like overriding a method, except that there is no calling the old one. The heading has to be the same as the old one's, and if there is no such routine, that is an error too.

```cas
replace def status line = "Score: 0"
replace def complaint for (scope) = "No such luck."
```
```play
>take moon
You can't see any such thing, unless you already have it.
>x moon
No such luck.
```

`complaint for` has versions, and only the most general was replaced. To replace one of the others, give its `when` as well. To add a version you don't need `replace`, since that is a new one.

`Open Standard Library` in Intfic shows all of the library's routines. To change what an action does, write a rule instead: it can be about one object.

For bigger changes, have a library of your own. `ca library <folder>` writes out the usual one, and a file of it beside your game is used in place of the one with the same name. Or make a new file that begins with `use stdlib.cai`, and begin your games with that.

A library of your own is compiled again with every game, which takes about a tenth of a second. `ca image mylib.cai` does it once, and leaves the result beside it in `mylib.image`. Games that begin with `use mylib.cai` then use that. When you change the library, or have another version of `ca`, the image is made again by the next game that uses it. It can always be deleted. If you have only changed some of the usual files, it is `ca image stdlib.cai`, in the same folder. The usual library never needs one, even if there is a copy of it beside your game, as `ca` comes with it compiled already.

## New grammar

Most stories never need this part.

Every `def` makes a pattern: a shape of words, with holes in it. So far, each hole has been only a name, such as `(x)`, and has held a value. A hole can also have a kind after its name, as in `(body: closure)`, which says what else it can hold. With kinds, a `def` can do what an ordinary routine can't:

* change a variable that it is given
* take code, and run it later, several times, or not at all
* make a new name
* take words that mean nothing elsewhere

`if` and `for each` are made in this way, in `kernel.cai`. A `def` can also begin with `in` and the name of a group, which is a set of patterns that can fill a hole, and with `at` and a level, which is its precedence.

```cas
def double up (where: closure) = @poke(@address-of(where), where * 2)
gold is 5
double up gold
say gold

def at statement: repeat (body: tail) until (test: closure question) {
	body
	while not test, body
}
repeat {
	gold += 1
} until gold > 12
say gold

def in speeds: slowly/carefully = 1
def in speeds: at full speed = 10
def distance walked (speed: speeds) = speed * 3
say distance walked at full speed

level power is before multiplicative
def at power: (x) to the power (n) {
	let result be 1
	repeat n times, result is result * x
	result
}
say 2 * 3 to the power 2
```
```says
10
13
30
18
```

What a hole can take:

* nothing: any value, worked out first
* `list`, `object`: only a list, or only an object. Usually there is no need to say, as it can be told from what the pattern does
* `value`: only what is sure not to be true or false, as the 3 in `gold is 5 or 3`
* `closure`: any code, not run until it is named
* `question`: a condition, as after `if`. `closure question` is not evaluated until it is named.
* `tail`: a closure, written as a comma and some code, or braces
* `fresh`: a new name. `tail using item` on a later hole puts the name `item` in scope there.
* `property`, `variable`: the name of one
* `word`, `digits`, `rest`: text
* the name of a group, like `speeds` above, which `def in` adds to

A command can be written this way too: `when typing "hug [x: visible]"` is `def in command: hug (x: visible)`.

A pattern's level is its precedence. The list of levels is at the top of `kernel.cai`, and `level` adds one, before the patterns that use it. An ordinary `def` groups tightly, so that `twice 5 - 1` is 9. Something that is a whole statement, like `repeat` above, should be `at statement`.

`when` chooses between versions by value, so it can only be used if every hole is a plain name. To choose by what was written, use `provided` in the same place: if the test after it fails, the words are read in some other way.

`design.md` has the rest, including how to define something that can be both a statement and an expression.

### Names for an editor

An editor such as Intfic can list what could be written at the cursor. It knows the words of your patterns already. If you make a new way to declare something, tell it about the names with a pattern in the group `autocomplete`, which every line is matched with once the whole story has been read:

```cas
def in declaration: (name: fresh) is a spell costing (n: digits) = @declare-object(name)
def (spell) is a spell costing (n: digits) = say "[spell]: [n]"
def in autocomplete: (name: fresh) is a spell costing (n: digits) = @autocomplete-offer(name, "spell for [n]")
frotz is a spell costing 5
```
```says
Frotz: 5
```

Now `frotz, spell for 5` is in the list. In place of the text you can put code in braces, which is run each time the list is wanted. It returns a list of two things: how reasonable the name is there, out of 100, and the text. `@typed-line()` is the line so far. In `objects.cai`, this is how adjectives go to the top after `is`.

### New grammar during play

A `def` in a block takes effect when the block runs. This teaches the player a word:

```cas
def in rune: ash = "It smoulders."
when typing "carve [effect: rune]", say effect
when typing "read the stone" {
  say "One of the runes is an oak."
  def in rune: oak = "It creaks."
}
```
```play
>carve ash
It smoulders.
>carve oak
I don't understand that sentence.
>read the stone
One of the runes is an oak.
>carve oak
It creaks.
```

`undo` takes the word away again, and saving keeps it. If there is already a pattern with the same heading, the new one takes its place, and everything that used the old one uses the new.

The game's own code has been read by the time it is played, so a new routine is no use to it. New commands are, and so are new words for a hole in one.

### New quotes, brackets and comments

There are three more groups for finding where code ends, and not what it means:

* `whitespace` is what counts as space, such as a comment.
* `delimited` is what a line can end inside without ending the statement, such as a block.
* `continuing` is what a line can begin with to go on with the statement above it, such as `else`.

This adds a quote that can go over several lines, and a comment that can go in the middle of one:

```cas
def in delimited: <<(text: raw except >)>>
def <<(text: raw except >)>> = text
def in whitespace: ~(text: raw except ~)~

say ~ twice, for luck ~ <<Two
lines>>
```
```says
Two
lines
```

`raw except >` is a run of characters up to a `>`, whatever they are. The first `def` only says that `<<` to `>>` stays together. The second says what it means. Without the first, the statement would be `say <<Two`. The first and last have no `=`, since only the pattern matters. Any `def in` a group of your own can leave it out too.

"Dividing up a file" in `design.md` has the details.

### Running code from the prompt

A command can have a hole that takes code, which is all that an eval command needs. This makes two: `eval` runs something, and `print` says what something is.

```cas
def in always: eval (code: closure) = @run(code)
def in always: print (value: phrase) = say value

The coin is an item in the den
gold is 5
```
```play
>eval gold is 7
>print gold * 2
14
>eval player.take the coin
Taken.
>print the coin's location is player
true
```

`always` is the group for commands that don't take a turn, such as `undo`. Because they aren't turns, `undo` doesn't take back what `eval` did by itself. Put them in `command` instead if you want that, and each will then be a turn.

What is typed can use everything in the story, but can't declare anything new, such as a room or a `def`. For that there is `run source`, which takes text and reads it as if it were at the end of your game:

```cas
when typing "run [code: rest]" {
  let answer be run source code
  if answer is not nothing, say answer
}
replace def complain about source (mistake) = say "The machine whirrs. [mistake]"
```
```play
>run The brick is an item in the den
brick
>take brick
Taken.
>run silver is 3
>run def doubled (x) = x * 2
>run doubled silver
6
>run when typing "hum", say "Hmm."
>hum
Hmm.
>run wibble
The machine whirrs. I can't read this from "wibble".
>undo
Undone.
```

It returns what the last line of the text returned, which for a new object is the object. If there is a mistake anywhere in it, none of it is done, and `complain about source` says so. `undo` takes back what it did, as long as the command takes a turn, and what it made is saved with the game.

`what was typed` is the whole of the player's last command, just as it was typed. This runs any line that isn't a command:

```cas
replace def misunderstand (report) {
  let answer be run source what was typed
  if answer is not nothing, say answer
}
gold is 5
```
```play
>gold * 2
10
>gold is 7
>gold
7
>i
You are carrying nothing.
```

A line that isn't a command takes no turn, so `undo` doesn't take back what it did by itself.

Nothing else lets the player run code, so leave these out of the game you give people. To keep them apart, put them in a file such as `debug.cai` beside the game, and take out the line `use debug.cai` when it is finished. It makes the story file bigger too, since the compiler can't leave out any of the library.

For your own testing you may not need them. The Executor, in Intfic's debug tools, runs a line of code in any game that was compiled with the tools open.

## Which to use

* It works something out, or does something simple: a `def`.
* It depends on what sort of value it is given: a `def` with versions.
* It is something an object can be: an adjective, or a `def` with `is` if it follows from something else.
* Someone does it, and it could be refused or noticed: an action.
* It happens because something else did: a rule, `becomes`, or an event.
* It takes a block, a new name or a variable to change: a `def` whose holes have kinds.
