# [has-values-of]

**Text:** "As long as a card exiled with this creature is a creature card, this creature has the power, toughness, and creature types of the last creature card exiled with it. It's still a Shapeshifter." (Duplicant)

**Tree:** `Static::HasValuesOf { what, values: [Power, Toughness, CreatureTypes], of, still }`, `of` with `Quant::Last` ("the last", only of cards exiled with an object)

**Status:** settled by Duplicant's rulings: the power and toughness are base values (layer 7b), so counters and other effects still apply, and are updated as the exiled card's change; the creature types replace its own (layer 4) but for the subtypes "It's still a …" keeps; "the last" is the exiled card with the latest timestamp. 1 corpus line
