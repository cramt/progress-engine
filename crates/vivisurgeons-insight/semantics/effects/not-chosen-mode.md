# [not-chosen-mode]

**Text:** "choose one that hasn't been chosen —" (Demonic Pact, Captive Audience, Three Bowls of Porridge), "choose one that hasn't been chosen this turn —" (Breeches, Eager Pillager)

**Tree:** `Modal { choose: NotChosen(One, Ever | ThisTurn), modes }`: one node, `Since` saying how far back the modes already chosen count; b107 folded the this-turn-only variant before it into `NotChosen(c, ThisTurn)` (8 trees, identical after the rename)

**Status:** settled (b107): the modes are tracked by the one object whose ability it is, whoever controlled it when they were chosen, and a mode chosen for an instance that never resolved still counts (Demonic Pact's rulings). A new object has chosen none (CR 400.7), which is what `Ever` means: since this object came to be. With no mode left the ability is removed from the stack (CR 700.2b). Any other span ("this combat") is no `Since` and doesn't parse. Open, unread: Lita, Little Orphan Amphibian and The Fantastic Four write "this turn." before the bullets, which needs a named rewrite for the period; Zuko, Conflicted adds "and you lose 2 life" to the choice; The Toymaker's Trap chooses a number, not a mode
