# [different-values-among]

**Text:** "where X is the number of different mana values among cards in your graveyard" (All-Seeing Arbiter)

**Tree:** `Amount::DifferentValuesAmong { stat, among }`

**Status:** settled: how many distinct values of the stat the objects have between them, one per value however many objects share it; "powers" reads the same way. Not "of cards" (the near miss). All-Seeing Arbiter, Celebrate the Harvest ("the number of different powers among creatures you control"); 2 corpus abilities (b64). Atemsis, Azor's Gateway and Long Rest say "cards with N or more different mana values", no count, and still fail

---

**Text:** "As long as there are five or more mana values among cards in your graveyard, this creature gets +2/+2" (Snooping Newsie, Aven Heartstabber, Syndicate Infiltrator), "… unless there are five or more mana values among cards in your graveyard" (Tainted Indulgence), "This spell has flash as long as …" (Graveyard Shift)

**Tree:** `AmountIs { DifferentValuesAmong { stat: ManaValue, among }, Ge, N(5) }`, rendered "there are N or more mana values among …"

**Status:** settled (b111): N or more mana values among the cards is N or more distinct values among them, the count this row already defines, as "there are four or more card types among" counts types (CR 202.3: an object's mana value is one number, so each card adds at most one value).

---

**Text:** "Draw a card for each different mana value among nonland permanents you control" (Lunar Insight; also Sudden Insight), "Put a +1/+1 counter on it for each different mana value among nonland cards you own in exile with study counters on them" (Kianne), "This spell costs {1} less to cast for each different mana value among cards in your graveyard" (Oskar, Rubbish Reclaimer; also Eris, Roar of the Storm)

**Tree:** the same `DifferentValuesAmong { stat: ManaValue, among }` as the trailing "for each", read where "for each card type among" is: a draw `Repeat`s, a counter's amount takes it (`per_count`), a cost is `CostChangePer { per }`

**Status:** settled (b121): "for each different mana value among X" counts once per distinct value, the count this row defines, as "for each card type among" counts types ([for-each-card-type]). b122: "for each different power among" and "different toughness" read the same way (Golden Ratio; Loot, the Nexus and Selvala, Eager Trailblazer add that much mana); a "different" that is no stat ("different color") is refused (near miss in `round_b121::for_each_different_mana_value`). Unread: Atemsis, Azor's Gateway and Long Rest, as above; Celestial Judgment's leading "For each different power among creatures on the battlefield, choose a creature with that power" (a loop binding the value).
