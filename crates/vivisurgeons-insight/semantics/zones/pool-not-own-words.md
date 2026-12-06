# [pool-not-own-words]

**Text:** "If you do, you may put a creature card that shares a creature type with enchanted creature from among them onto the battlefield" (Call to the Kindred)

**Tree:** "from among them" (`FromAmong`, a pool reference) is never an object said inside the same object the reference sits in: here the look's `Made` cards, not "enchanted creature"

**Status:** settled: the pool is what the card is chosen from, so it cannot be part of that card's own description; the nearest object said before "them" was the enchanted creature inside "a creature card that shares a creature type with …", so the pick named no pool and the reference was left `Unresolved` (b42, 1 corpus tree; lint unresolved-reference 44 -> 43). Only where another object is left to name
