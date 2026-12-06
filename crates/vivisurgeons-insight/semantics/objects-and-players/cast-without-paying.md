# [cast-without-paying]

**Text:** "You may cast spells from your hand without paying their mana costs", "Once during each of your turns, you may cast an instant or sorcery spell from your hand without paying its mana cost"

**Tree:** `Static::CastPaying { what, zone, cost: [], rather: true }`

**Status:** settled: CR 118.9 names "You may cast [this object] without paying its mana cost" as an alternative cost, so the static is the permission `CastPaying` already is with an alternative cost of nothing, as "by paying {0} rather than paying their mana costs" is with {0}. The effect form ("you may cast it without paying its mana cost" at resolution) stays `Cast { payment: Free }`, and "this spell" stays `CastWithoutPaying` (Omniscience, Dracogenesis, Fires of Invention, Omnipresence, Tamiyo, Field Researcher's emblem, Vision, Spectral Synthezoid, Zaffai and the Tempests; 7 corpus abilities)
