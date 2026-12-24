# [unless-tap]

**Text:** "When this land enters, sacrifice it unless you tap an untapped permanent you control." (Command Bridge), "sacrifice this enchantment unless you tap an untapped creature you control" (Koskun Falls), "unless you tap an untapped artifact or land you control" (Public Thoroughfare)

**Tree:** `Unless { effect: Sacrifice { .. }, who: You, cost: [TapUntapped(Objects { quant: One, filter: Filter { alts: [[State(Untapped), ..]], .. } })] }`

**Status:** settled (b119): the unless cost is the cost an activated ability writes "tap an untapped creature you control" (`Cost::TapUntapped`, as `mana.rs` reads it), paid or not by you (CR 118.12a). `unless_costs` reads "tap" only before objects every alternative of which says "untapped"; near miss in unit test `unless_you_tap_an_untapped_permanent`, "unless you tap a permanent you control" is not read. 0 trees moved. Unread: Hollow Warrior's "can't attack or block unless you tap an untapped creature you control not declared as an attacking or blocking creature this combat", a restriction's cost
