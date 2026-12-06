# [mana-from-spent]

**Text:** "if mana from a Treasure was spent to cast it", "If mana from a Treasure was spent to activate this ability", "… to cast it or activate it"

**Tree:** `Condition::ManaFromSpent { from, on: SpentFor }`

**Status:** settled: true if any of the mana paid was produced by such a source (CR 106.3, a mana's source). "it" is the trigger's spell (Bound) or this card (SelfRef) by the referent rule; Vazi's trigger has two events and no one object, so its "it" stays Bound (open)
