# [with-its-stat]

**Text:** "destroy all permanents with that spell's mana value" (Celestial Kirin), "discards all cards with that spell's mana value" (Infernal Kirin), "target creature with that spell's mana value" (Skyfire Kirin)

**Tree:** `Post::With(Compare { stat: ManaValue, op: Eq, value: ManaValueOf(<reference>) })`, the node "with mana value equal to that spell's mana value" reads to; rendered that way, taking the short form through one named rewrite (`syn::with_its_stat`)

**Status:** settled (b113): an object "with that spell's mana value" has a mana value equal to it; the wording names one number. Only mana value after a "that" reference is read (near miss in unit test `with_that_spells_mana_value`: power is refused, no card says it). Unread: "for each of that spell's colors" (Ancient Cornucopia, Boreal Outrider, Moonveil Regent, Ramos, Dragon Engine; Opal Titan's "protection from each of that spell's colors")
