# CalmAdventure

**This is a very early pre-alpha.** The language changes from week to week, and stories and saved games made with one version often don't work with the next.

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
* `cargo run -- build games/bedroom.cas` writes `bedroom.cax`, which plays without compiling. `--release` leaves out what is only for testing, and which line of the source each part came from. `--debug` leaves nothing out, for Intfic's debug tools.
* `cargo run -- list bedroom.cax` writes out what is in a story file, code and all, to be read.
* `cargo run -- check games/bedroom.cas` only looks for mistakes.
* `cargo run -- library <folder>` writes out the standard library, to read or to change.
* `cargo run -- image mylib.cai` compiles a library of your own once, so that stories that begin with it don't have to.

Intfic, in [Lightspeed](https://github.com/CalmComputers/lscs), plays `.cax` files and has an editor for writing them. Building Intfic builds this repository, from a folder beside Lightspeed's, and it comes with the `calmadventure.dll` that makes. There are no more releases here.

`docs/start.md` makes a small game in one page. `docs/guide.md` goes further, and `docs/design.md` is how it all works. `docs/cavm.md` is the specification of the virtual machine, with every opcode. `docs/book` is a book, still being written, with a file for each chapter: `cargo run --example book` puts them together in `target/book`, as one text file and one web page. `games/house.cas` uses most of the standard library, which is in `stdlib/`, and `games/blackjack.cas` is a game made of lists, `let` and cards. `games/guess.cas` has no rooms, and uses the smaller `ministdlib.cai`.
