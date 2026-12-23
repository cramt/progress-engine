# [spend-not]

**Text:** "{T}: Add {C}{C}. This mana can't be spent to cast nonartifact spells." (The Mightstone and Weakstone), "This mana can't be spent to cast spells from your hand" (Vhal, Heartwood Crafter, Karolina Dean), "This mana can't be spent to pay generic mana costs" (Jegantha, the Wellspring)

**Tree:** `Effect::SpendNot(uses)` (an effect since b118, [spend-this-mana]), the uses `spend_uses` reads for "Spend this mana only …", and `SpendUse::GenericCosts` for "to pay generic mana costs"

**Status:** settled (b53): what the mana may not pay for, and it pays for everything else, so it is not `SpendOnly` of the complement: Mightstone's {C}{C} still pays an ability's cost. Jegantha's mana pays only the coloured symbols of a cost, never its numerical or {X} part, which is the generic mana (CR 107.4b). Other "to pay … mana costs" phrases are not this row
