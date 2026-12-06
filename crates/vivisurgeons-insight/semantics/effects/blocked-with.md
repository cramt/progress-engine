# [blocked-with]

**Text:** "Whenever this creature blocks a creature", "… becomes blocked by a creature", "… blocks or becomes blocked by a non-Wall creature"

**Tree:** `Event::BlockedWith { what, other, how: Blocks | BlockedBy | Either }`

**Status:** settled (b31, from b29's parked patch): a block between the two, `what` on the side `how` says (CR 509.1a, 509.1h); "that creature" is `other`. Not `Blocks(what)` with a filter: the other creature is an object the effect names
