# CalmAdventure

A language and player for interactive fiction, somewhere between Inform 7 and WolfMOO. Everything in it, punctuation included, is a pattern, and the player's commands are read by the same matcher as the source.

```
use stdlib.cai
the bedroom is a room
play begins here
description "This is the bedroom."
preparing is an action of gen-actor
when preparing {
  say "You get ready to adventure!"
  player.win
}
when typing "prepare", player.prepare
```

* `cargo run -- play games/bedroom.cas` compiles a story and plays it. `--seed 1` makes its dice repeatable, and commands can be piped in.
* `cargo run -- build games/bedroom.cas` writes `bedroom.cab`, which plays without compiling.
* `cargo run -- check games/bedroom.cas` only looks for mistakes.

`docs/design.md` is how it works. `games/house.cas` uses most of the standard library, which is in `stdlib/`, and `games/blackjack.cas` is a game made of lists, `let` and cards.
