# [measure-not-candidate]

**Text:** "If it's a creature card with power less than or equal to ~'s power, put it onto the battlefield" (Grenzo, Dungeon Warden)

**Tree:** the "it" after the condition is the object the condition is about (`Bound(0)`, the milled card), not the card whose power was the measure

**Status:** settled: the card's own power, toughness or mana value said inside a condition about an object already said measures that object and introduces nothing; it is no candidate for a later bare reference while that object is ([backref], [binders]). Counted counters ("three or more counters on ~, sacrifice it") are not a measure of another object and keep the card. b48, 1 tree
