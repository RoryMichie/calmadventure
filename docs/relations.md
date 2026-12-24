# Relations: a plan

What is built is described in `design.md`, under "Variables and properties" and "Lists". This is what is left, and why it is the way it is. The syntax is a sketch.

## Done

1. Conditions on lists without `it`.
2. Relations in the VM, with `location` and `contents` made one, and `for each dog in the kennel (x)`.

## Pathfinding

The cost of an edge is a routine, and `nothing` means it can't be crossed, so that a locked door stops those without the key. Dijkstra to begin with, and a negative cost is an error. Bellman-Ford could be added without changing the syntax.

A watched route is asked again when its relations change, or anything its costs looked at.

## Values on edges

An edge can carry a value, in relations that ask for it. It is for what edges share: the two edges between a pair of rooms carry the same door. A number can be a weight. What is true of only one edge is a property of something, and not the relation's business.

A door is then in neither room. `everything visible` adds whatever the exits of the room carry.

## Directions

Each direction is a relation of its own, many to one, as north and up can both lead to the attic. Pathfinding can look through several relations at once. For now an exit is still a property of the room, kept under the direction.
