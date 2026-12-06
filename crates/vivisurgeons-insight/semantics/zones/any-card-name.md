# [any-card-name]

**Text:** "As this artifact enters, look at an opponent's hand, then choose any card name" (Sorcerous Spyglass, Anointed Peacekeeper)

**Tree:** `Choice::CardName` of a bare card, the node "choose a card name" makes; rendered "a card name", taking "any card name" through one named rewrite (`syn::any_card_name`)

**Status:** settled (b52): CR 201.4, a chosen card name is "the name of a card in the Oracle card reference", whether or not it was seen in the hand; "any" restricts nothing. Only the bare phrase: "any nonland card name" is not read by it. A card name with characteristics is CR 201.4a, the filter of the card it names (`Choice::CardName(Filter)`, 28a196fa)
