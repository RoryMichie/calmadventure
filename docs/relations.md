# Relations

This was a plan, and all of it is built. How it works is in `design.md`, under "Variables and properties" and "Lists", and in `cavm.md` 5.2. How to use it is in `guide.md`. This is why it is the way it is, and what was left out.

## Decisions

* **Links aren't objects.** One can carry a value, and that is all. It is for what the link shares between its ends: both ways through a doorway carry the same door. What is true of only one end is a property of that end.
* **Any relation can carry values.** The plan was for a relation to declare that it did. It costs nothing where it isn't used, so there is nothing to declare.
* **The cost of a link is a routine.** `nothing` means it can't be followed, so a locked door stops those without the key.
* **A closed door doesn't stop a route**, since whoever is going can open it. It does stop the player from walking through. A story can say otherwise with a version of `cost of`.
* **Each direction is a relation of its own**, many to one, as north and up can both lead to the attic.
* **A door is in neither room.** `everything visible` adds the doors of the player's room.

## Left out

* **Negative costs** are an error. Bellman-Ford would allow them without a change to the syntax.
* **Nothing opens doors by itself.** For a character that follows a route, the story has to open what is in the way.
* **Finding what is nearest**, or everything within some distance, takes a path to each. It would be one search in the VM, if a story wants it.
