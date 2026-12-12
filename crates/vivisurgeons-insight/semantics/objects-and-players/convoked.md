# [convoked]

**Text:** "When this creature enters, put a +1/+1 counter on each creature that convoked it." (Venerated Loxodon; Zephyr Singer's flying counter), "where X is the number of creatures that convoked this creature" (Knight-Errant of Eos), "Each creature that convoked this spell connives." (Lethal Scheme)

**Tree:** `Post::Convoked(SelfRef)` on the creatures: each creature tapped to pay for mana in this card's total cost as it was cast

**Status:** settled (b101): CR 702.51c, "A creature tapped to pay for mana in a spell's total cost this way is said to have "convoked" that spell." On a card's own text "it", "this spell" or "this creature" is the card (CR 700.7, as "used to craft it" is), so the post holds `SelfRef`; the permanent's enters trigger asks about the spell it was. Only the card: "that convoked a spell" is not read (unit test). Siblings swept (grep of baseline.snap.unparsed for "convoked"): 6 lines, 4 read now; Ancient Imperiosaur ("enters with two +1/+1 counters on it for each creature that convoked it" breaks at the period: an enters-with count "for each" is not read) and Everything Comes to Dust ("except those that share a creature type with a creature that convoked this spell", breaks at "a") unread.
