# [self-and]

**Text:** "During your turn, ~ and enchantment creatures you control have trample, lifelink, and ward {2}" (Yuna, Hope of Spira), "this Spacecraft and creatures you control have hexproof", "this creature and land creatures you control get +2/+2"

**Tree:** `Quant::SelfAnd(SelfRef)` with the group's filter: this card and the group, one set

**Status:** settled: the static applies to whatever its text indicates (CR 611.3a), the card and every object of the group, each once, so a card that is also in the group (Yuna is an enchantment creature) is not counted twice; "~ and other Knights you control" is `WithOthers`, the same set said with "other". b122: the card by name (`~`) reads as "this creature" did, only before "and": "~ or a creature you control" is not this arm's (`round_b122::named_card_and_a_group`)
