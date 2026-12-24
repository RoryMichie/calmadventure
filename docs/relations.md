# Relations: a plan

None of this is built yet, except the first step. The syntax is a sketch.

## What they are

A relation is a pair of properties that the VM keeps in step, with how many there can be at each end. It generalises `contents is the inverse of location`, which is one to many.

```
location relates many entities to one entity, with inverse contents
friends relates many people to many people, both ways
spouse relates one person to one person, both ways
```

They are read as properties are: `Bob's friends contains Ann`. Verbs for them are ordinary `def`s. An option such as `without loops` would do what `move` checks by hand now.

They belong in the VM, for keeping both ends in step, undo, watching, and quick pathfinding.

## Values on edges

An edge can carry a value, in relations that ask for it. It is for what edges share: the two edges between a pair of rooms carry the same door. A number can be a weight. What is true of only one edge is a property of something, and not the relation's business.

A door is then in neither room. `everything visible` adds whatever the exits of the room carry.

## Directions

Each direction is a relation of its own, many to one, as north and up can both lead to the attic. Pathfinding can look through several relations at once.

## Pathfinding

The cost of an edge is a routine, and `nothing` means it can't be crossed, so that a locked door stops those without the key. Dijkstra to begin with, and a negative cost is an error. Bellman-Ford could be added without changing the syntax.

A watched route is asked again when its relations change, or anything its costs looked at.

## Order

1. Conditions on lists without `it`. Done.
2. Relations, with `location` and `contents` made one.
3. Pathfinding.
4. Values on edges, and doors.
