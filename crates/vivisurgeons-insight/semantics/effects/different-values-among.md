# [different-values-among]

**Text:** "where X is the number of different mana values among cards in your graveyard" (All-Seeing Arbiter)

**Tree:** `Amount::DifferentValuesAmong { stat, among }`

**Status:** settled: how many distinct values of the stat the objects have between them, one per value however many objects share it; "powers" reads the same way. Not "of cards" (the near miss). All-Seeing Arbiter, Celebrate the Harvest ("the number of different powers among creatures you control"); 2 corpus abilities (b64). Atemsis, Azor's Gateway and Long Rest say "cards with N or more different mana values", no count, and still fail

---

**Text:** "As long as there are five or more mana values among cards in your graveyard, this creature gets +2/+2" (Snooping Newsie, Aven Heartstabber, Syndicate Infiltrator), "… unless there are five or more mana values among cards in your graveyard" (Tainted Indulgence), "This spell has flash as long as …" (Graveyard Shift)

**Tree:** `AmountIs { DifferentValuesAmong { stat: ManaValue, among }, Ge, N(5) }`, rendered "there are N or more mana values among …"

**Status:** settled (b111): N or more mana values among the cards is N or more distinct values among them, the count this row already defines, as "there are four or more card types among" counts types (CR 202.3: an object's mana value is one number, so each card adds at most one value).
