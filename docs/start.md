# A first game

This page makes a small game, a few lines at a time. Put each piece at the end of the same file, `breakfast.cas`, and play it with `ca play breakfast.cas`.

After each piece is what you get. The lines that start with `>` are typed by the player.

## Two rooms and a bottle of milk

```cas
use stdlib.cai

story title is "Breakfast"

The kitchen is a room
play begins here
description "Sunlight, and a cold stove. The pantry is north."

The pantry is a room
description "Shelves, mostly bare. The kitchen is south."
The pantry is north of the kitchen

Some milk is an item in the pantry
description "Half a bottle."
```
```play
>north
Pantry
Shelves, mostly bare. The kitchen is south.
You can see some milk here.
>take milk
Taken.
>x milk
Half a bottle.
```

`description` is about whatever was made last. The library already knows how to go, take, drop, look and so on.

## A cat

```cas more
hungry is an adjective

The cat is a gen-actor in the kitchen
description "Grey, and [if cat is hungry, "hungry" else "asleep"]."
The cat is hungry
```
```play
>x cat
Grey, and hungry.
```

A `gen-actor` is anything that can act. An adjective is something an object can be or not be. Square brackets in a quote hold code, which is worked out when the quote is printed.

`cat is hungry` is written twice here. **On a line of its own, it makes the cat hungry. Anywhere else, it is a test of whether the cat is hungry.** Everything in the language works this way.

## Feeding it

```cas more
when giving the milk to the cat {
  say "The cat drinks it all, and curls up."
  remove the milk from play
  the cat is not hungry
} instead

each turn if the cat is hungry, say "The cat is watching you."
```
```play
>north
Pantry
Shelves, mostly bare. The kitchen is south.
You can see some milk here.
The cat is watching you.
>take milk
Taken.
The cat is watching you.
>south
Kitchen
Sunlight, and a cold stove. The pantry is north.
You can see a cat here.
The cat is watching you.
>give milk to cat
The cat drinks it all, and curls up.
>x cat
Grey, and asleep.
```

`when` starts a rule. The library has a rule for giving too, which prints that nobody is interested. `instead` puts yours in its place; without it, both would run.

What a rule does is written as a comma and one statement, or as a block of statements in braces.

## An action of your own

```cas more
stroking is an action of person
when stroking something, say "That does nothing for either of you."
when stroking the cat, say "It pretends not to notice." instead
when stroking the cat and the cat is not hungry {
  say "It purrs. You sit down on the floor beside it."
  player.win
} instead

when typing "stroke/pet [x: visible]", player.stroke x
```
```play
>stroke cat
It pretends not to notice.
The cat is watching you.
>stroke me
That does nothing for either of you.
The cat is watching you.
```

`when typing` says what the player can type. `[x: visible]` is anything in sight, and is called `x` afterwards.

The rule that fits most closely wins: one about the cat over one about anything, and one that also needs the cat not to be hungry over both.

## Words of your own

```cas more
def sound of (x) = "nothing at all"
def sound of (x) when x is the cat = "a faint purr"
def (x) is noisy = x is the cat and x is not hungry

when typing "listen to [x: visible]" {
  say "You hear [sound of x]."
  if x is noisy, say "It's quite loud, in fact."
}
```
```play
>listen to me
You hear nothing at all.
The cat is watching you.
>listen to cat
You hear a faint purr.
The cat is watching you.
```

`def` makes a routine. A name in round brackets is a hole, to be filled with a value. A routine can have several versions, each for `when` something is so.

`x is noisy` now works anywhere that `is hungry` does: `x is not noisy`, `a noisy item`, `when the cat becomes noisy`.

That's the whole game. `guide.md` goes further into all of this.
