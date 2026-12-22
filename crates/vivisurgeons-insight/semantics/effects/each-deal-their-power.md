# [each-deal-their-power]

**Text:** "Up to two target creatures you control each deal damage equal to their power to target creature an opponent controls." (Allies at Last), "One or two target creatures you control each deal damage equal to their power to target creature an opponent controls." (Common Goal), "Up to two target creatures you control each deal damage equal to their power to another target creature." (Band Together)

**Tree:** `Damage { source: <the targets>, n: PowerOf(Itself), to }`, Lukka's "Each creature you control deals damage equal to its power to each opponent" over the targets.

**Status:** settled (b116). Each target is a source of its own damage, equal to its own power: [each-itself]'s `Itself`, never one `Bound` power for the set. Only a source of more than one target (`Target { n }` with `n` other than 1): "Target creature you control each deal damage equal to their power to target creature." stays unread (near miss in `round_b116::each_deal_their_power`), and the renderer says "each deal … their power" for that source alone, since a single bite's "its power" reaches it as the same shape. Unread siblings: Friendly Rivalry and Graceful Takedown, whose source is two target phrases joined by "and" ("Target creature you control and up to one other target legendary creature you control each deal …").
