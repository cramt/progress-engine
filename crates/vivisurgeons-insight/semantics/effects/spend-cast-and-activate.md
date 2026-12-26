# [spend-cast-and-activate]

**Text:** "Spend this mana only to cast Elf spells and activate abilities of Elf sources." (Woodland Weavemaster)

**Tree:** `uses: [Cast(Elf spells), ActivateAbilityOf(Elf sources)]`, the same two uses "to cast Elf spells or activate abilities of Elf sources" gives; named rewrite `syn::spend_cast_and_activate` takes "and" for "or" in the round trip, for that pair only.

**Status:** settled (b141): a spending restriction says what the mana may be spent on (CR 106.6), and one mana is spent on one spell or ability, so "and" here cannot mean a use that is both; it lists the two permitted uses, as the "or" spelling (Elemental, Dragon, Myr and artifact lines) does. Only a cast then an activation: "to activate abilities of Elf sources and cast Elf spells" stays unread (near miss in `round_b141::spend_to_cast_and_activate_is_either_use`, which fails when any pair is taken). The only such line in the corpus. +1 ability.
