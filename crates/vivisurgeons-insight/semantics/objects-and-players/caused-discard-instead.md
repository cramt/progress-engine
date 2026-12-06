# [caused-discard-instead]

**Text:** "If a spell or ability an opponent controls causes you to discard this card, put it onto the battlefield instead of putting it into your graveyard"

**Tree:** `Static::Replacement { event: CausedBy { by, Discards { You, SelfRef } }, instead: [InsteadOf { then: Move { SelfRef, Battlefield }, of: Move { SelfRef, Graveyard(You) } }] }`

**Status:** settled: the card is still discarded, and only where it goes is replaced, so the event is the discard as it happens (no "would", as "If a land is tapped for two or more mana") and the `InsteadOf` says what is replaced. The renderer prints the form without a second "instead" first. Obstinate Baloth, Loxodon Smiter, Wilt-Leaf Liege, Nullhide Ferox, Dodecapod (b43, 5 trees)
