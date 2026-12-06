# [cast-paying]

**Text:** "You may cast this card from your graveyard by paying {2}{W} rather than paying its mana cost", "… by discarding a card in addition to paying its other costs", "You may cast that card by paying life equal to the spell's mana value rather than paying its mana cost"

**Tree:** `Static::CastPaying { what, zone, cost, rather }`, `Effect::CastPaying { what, cost, rather }`

**Status:** settled: "rather than" is an alternative cost applied to the spell by this ability, which its caster may pay instead of the mana cost (CR 118.9), and only one per spell (CR 118.9a); "in addition to" is an additional cost (CR 118.8). The costs are said with gerunds ("paying", "exiling", "sacrificing", "discarding"), the same costs as before a colon. Raffine's Guidance, Squee, Scourge of Nel Toth, Demonic Embrace, Festival of Embers, Primal Prayers, Into the Pit, Jadzi, The Infamous Cruelclaw (20 corpus abilities). "You may pay {0} rather than pay the mana cost for Zombie creature spells you cast" is the same alternative cost said with the cost first, `CastPaying { what: the spells, zone: None, rather: true }` (Rooftop Storm, Fist of Suns, Jodah, Conspiracy Unraveler's "collect evidence 10", Darksteel Monolith's "once each turn"; 10 corpus abilities)
