# [choice-except]

**Text:** "As it enters, choose a color other than blue." (Thriving Isle), "Choose a creature type other than Wall." (Mistform Mutant), "choose a card type other than creature or land" (Stenn, Paranoid Partisan); with "{T}: Add {U} or one mana of the chosen color." (Thriving Isle, Sea Gate)

**Tree:** `Choose(Choice::Except { of: <Color | CreatureType | CardType>, but: ["blue"] })`; the mana is `AddMana(Or([Symbols({U}), Of { n: N(1), pick: Stated, within: Some(Chosen) }]))`.

**Status:** settled (b95). An excluded value narrows what may be chosen and nothing else, so it is a field of the choice, not a condition after it: the values are the five colors (CR 105.1), the creature types and the card types, and `but` holds words that name values of `of` alone (the parser refuses "a color other than Wall", which names none). "Other than creature or land" excludes both. A later "the chosen color" or "that type" reads the choice as for a bare `Choice::Color`/`CreatureType`. `ManaAdd::Or` lists whole mana additions (b95, representation commit), so "{U} or one mana of the chosen color" is one choice between two additions, made as the ability resolves (CR 106.1a), like "{G} or {U}". Only a single mana by its color ("one mana of …") follows the symbols; "{U} or two mana of …" is refused.

Left: "a card name other than a basic land card name" (Desperate Research, Necromentia, Null Chamber) is a `CardName` filter, not this node; "a creature other than ~" (Esix) is objects.
