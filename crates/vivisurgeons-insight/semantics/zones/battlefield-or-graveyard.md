# [battlefield-or-graveyard]

**Text:** "exile up to three other target creatures from the battlefield and/or creature cards from graveyards" (Angel of Serenity, Aurelia's Vindicator), "up to one other target creature from the battlefield or creature card from a graveyard" (Savior of Ollenbock)

**Tree:** one target object whose filter is the permanent with `In(Battlefield)` and, in `or`, the card with `In(AGraveyard)`

**Status:** settled (b84): one "up to N" counts both kinds together, so it is one slot either may fill, as "target spell or nonland permanent" is; "and/or" and "or" say the same of a slot of one and of several. Only after "from the battlefield" and only a card from a graveyard: a hand card is refused (near miss). 2 abilities gained, and their linked "return the exiled cards" lines (CR 607.2a) now bind: `unresolved-reference` 32 -> 30
