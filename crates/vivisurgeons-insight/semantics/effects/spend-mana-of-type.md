# [spend-mana-of-type]

**Text:** "you may spend colorless mana as though it were mana of any color to cast that spell" (Abstruse Appropriation), "You may spend blue mana as though it were mana of any color to pay the activation costs of this creature's abilities" (Quicksilver Elemental), "You may spend mana as though it were mana of any color." (Chromatic Orrery)

**Tree:** `SpendAsAnyColor { mana, uses }` (the effect adds `dur`): `mana` is the one type of mana the permission covers, `None` for all mana; `uses` empty when the sentence names no use. "to pay the activation costs of X's abilities" is `ActivateAbilityOf(X)`, through one named rewrite (`syn::activation_costs`)

**Status:** settled (b62): CR 609.4b, the permission changes only how a cost may be paid, so with no use named it covers every cost the player pays; a named type of mana is the only mana that may pay as any color. Activating an ability is paying its activation cost (CR 602.2b), so the two phrasings are one use. "multicolored" names no type of mana (CR 106.1b) and stays unread; "to activate those abilities" (Drana and Linvala, Scheming Fence) and "Players may spend" (Mycosynth Lattice) are unread too
