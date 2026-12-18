# [cast-either-target]

**Text:** "You may cast up to one target instant card and/or up to one target sorcery card from your graveyard each with mana value X or less without paying their mana costs." (Finale of Promise)

**Tree:** two options in a row, `May { You, [Cast { what: up-to-one target, payment: Free }] }` each, the zone and properties said once after the second target (`In(Graveyard(You))`, `With(mana value ≤ X)`) copied onto the first; rendered as two options, taking the printed sentence through one named rewrite (`syn::cast_either_target`)

**Status:** settled (b113): Finale of Promise's ruling, "As Finale of Promise resolves, first you cast the target instant card and/or the target sorcery card in either order", so each cast is its own choice, and "and/or" between two up-to-one targets adds nothing to the targeting itself (either, both or neither may be chosen). Read only for "you may cast" and two up-to-one targets with "without paying their mana costs" (near miss in unit test `cast_either_target`: an "up to two" second target is refused). Unread: the same "and/or" list with other verbs, "Exile up to one target artifact, up to one target creature, …, and/or up to one target land" (Chaotic Transformation), "deals 1 damage to each of up to one target creature, up to one target player, and/or up to one target planeswalker" (Volatile Arsonist)
