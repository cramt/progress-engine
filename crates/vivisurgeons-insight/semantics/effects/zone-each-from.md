# [zone-each-from]

**Text:** "Spells your opponents cast from graveyards or from exile" (Aven Interrupter), "You may cast this card from your graveyard or from exile" (Squee, the Immortal), "Players can't cast spells from graveyards or libraries"

**Tree:** `Zone::AnyOf([a, b])` either way; named rewrite `syn::zone_each_from`: "from A or from B" -> "from A or B" (and "in" the same)

**Status:** settled: the repeated preposition is English ellipsis, not a second rule: either zone is the one the spell was cast or the card is moved from. The renderer says "from" before each zone or once (`from_zone`), and the round trip accepts both forms only through this rewrite (b39; 6 corpus abilities newly parsed). A trigger's "Whenever one or more cards are put into exile from your library and/or your graveyard" (Laelia, the Blade Reforged) and "… from graveyards and/or the battlefield" (Ketramose, the New Dawn) is `PutInto { from: AnyOf([..]) }`: a card from any of the zones counts, and the event says the zones as printed with "and/or" or "or" (b66, 2 abilities)
