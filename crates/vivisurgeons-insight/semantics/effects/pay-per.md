# [pay-per]

**Text:** "Counter target spell unless its controller pays {1} for each card in your hand", "sacrifice this creature unless you pay {1} for each other creature you control", "pays {2} plus an additional {2} for each card named ~ in each graveyard"

**Tree:** the payment `Cost::ManaPer { mana, per }`, after a fixed `Mana` for "plus an additional"

**Status:** settled: one payment whose amount is counted, so the spell is countered once if it isn't paid; the trailing "for each" read as a `ForEach` around the whole clause, which countered or sacrificed once for each object (Circular Logic, Override, Fettergeist, Phantasmal Sphere: 16 corpus trees). A reference in the counted objects is resolved as any other: Phantasmal Sphere's "for each +1/+1 counter on it" is the creature, SelfRef. A payment said as its own verb is the same: "that player may choose any number of tapped creatures … and pay {2} for each creature chosen this way" (Mudslide; ruling: "the entire payment is made at once") and "You may pay {2} for each wage counter on it" (Rogue Skycaptain) are one `Pay` of `ManaPer` (b87, 5 trees: Mudslide, Dream Tides, Magnetic Mountain, Thelon's Curse, Rogue Skycaptain; before, a `ForEach` around the `Pay`). A leading "for each creature you control, you may pay {2}" stays a loop
