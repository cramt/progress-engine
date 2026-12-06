# [descended]

**Text:** "At the beginning of your end step, if you descended this turn, scry 1" (Ruin-Lurker Bat), "If you descended this turn, you may choose both instead" (Molten Collapse)

**Tree:** `DidThisTurn(PutInto { what: a permanent card, to: Graveyard(player), from: Anywhere })`, `ast::descended`; the round trip takes "you descended this turn" through this named rewrite (`syn::descended`)

**Status:** settled: CR 700.11, "a permanent card has been put into that player's graveyard from anywhere this turn", Oracle's shorthand undone; the cards' rulings add that tokens are not cards and don't count, and that the card need not still be there. Only "this turn" is read. "The number of times you descended this turn" (The Mycotyrant) is not read yet: it is a count of those events, no condition. 9 corpus abilities (b61)
