# [exert-as-attacks]

**Text:** "You may exert this creature as it attacks. When you do, it deals 4 damage …", "If this creature hasn't been exerted this turn, you may exert it as it attacks", "Whenever you exert a creature"

**Tree:** `Static::ExertAsAttacks { what, then }`, `then` the linked "When you do" (`WhenYouDo`), empty when none is printed; `Event::Exerts { who, what }`

**Status:** settled: CR 701.43d, a static ability that is an optional cost to attack (CR 508.1g), with the reflexive trigger printed in its paragraph linked to it (CR 607.2h); the "it" there is the card, named before the trigger ([it-after-card-effect]). Combat Celebrant's condition is `Static::If { Not(DidThisTurn(Exerts { You, this creature })) }`. Glorybringer, Ahn-Crop Crasher, Themberchaud ("as he attacks"), Rohirrim Chargers' "attached to that creature" (`Bound`); 30 corpus abilities
