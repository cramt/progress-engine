# [adamant]

**Text:** "Adamant — If at least three green mana was spent to cast this spell, …" (Cauldron's Gift, Outmuscle, the Eldraine Paladins), "at least three colorless mana" (Desecrate Reality)

**Tree:** `ManaSpent { mana: Mana(["G", "G", "G"]), what: SelfRef }`, the condition "{G}{G}{G} was spent" already is; the label stays a `Labelled { label: "adamant" }`

**Status:** settled (b107): three mana of one color spent to cast it is that color's symbol spent three times, the test `ManaSpent` makes for "{G}{G} was spent": whether at least that much of that color was paid. The round trip takes "{W}{W}{W} was spent" and "at least three white mana was spent" through one named equivalence, `syn::mana_of_one_color`, for two or more of one color or colorless. One mana ("at least one white mana") and anything that is no color ("snow") are not read here. Open, wrong: Once and Future's "instead return those cards to your hand" binds only the second target (`LinkedBound { line: 0, binder: 0 }`, the card put on top), because [listed-objects] makes "those <plural>" both targets only when they are said in the same line; "those cards" is both cards (b107 handoff)
