# [pt-or-pt]

**Text:** "{1}: This creature gets +1/-1 or -1/+1 until end of turn" (Brightling, Endling, Shorecrasher Elemental), "Pay {E}: This creature gets +2/-2 or -2/+2 until end of turn" (Multiform Wonder), "{1}: Enchanted creature gets +1/-1 or -1/+1 until end of turn" (Pemmin's Aura)

**Tree:** `Effect::Or([Modify { what, pt: a, dur }, Modify { what, pt: b, dur }])`, the "one of them, by choice" node "create a Food token or a Treasure token" already is; rendered "<what> gets <a> or <b> <dur>". The object is said in both `Modify`s, so only an object that is the same thing each time it is named reads: this creature, enchanted creature. A target is refused ("Target creature gets +2/-2 or -2/+2", Shaper Parasite, Liliana of the Dark Realms): two `Modify`s would each choose a target, and CR 601.2c chooses a target once; a reference in the second bound to the card instead (tried in b111, reverted).

**Status:** settled (b111): the ability's controller picks one bonus as it resolves (CR 608.2d, choices an effect offers are made on resolution); the object gets that one alone. Unread: Shaper Parasite and Liliana of the Dark Realms (above).
