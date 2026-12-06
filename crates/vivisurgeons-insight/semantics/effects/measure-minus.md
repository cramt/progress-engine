# [measure-minus]

**Text:** "where X is the number of cards in their hand minus 4" (Black Vise, Iron Maiden, Ivory Tower), "… minus the number of cards in that player's hand" (Bulwark, Dark Suspicions), "4 minus the number of cards in their hand" (Storm World), "its mana value minus 4" (Runadi)

**Tree:** `Amount::Minus(a, b)`, `b` a number or a measure

**Status:** settled (b54): the amount after "minus" is taken from the one before it. A negative result is 0 where the number is used (CR 107.1b), which is the engine's to apply, not the tree's. "… minus X" in a "where X is" is refused: it would define X by itself
