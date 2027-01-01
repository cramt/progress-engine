# [is-a-with-list]

**Text:** "~ is a Dragon with base power and toughness 4/4, flying, and "{R}: Dragons you control get +1/+0 until end of turn."" (Goddric, Cloaked Reveler); "Enchanted creature loses all abilities and is a Citizen with base power and toughness 1/1 and "{T}: Add {C}" named Humble Merchant." (Honest Work)

**Tree:** `[Is, BasePt, Modify { has }, HasAbility, …]`, each item of the "with" list its own static on the one subject, in the order written, then `IsNamed` ([is-named]) where a name follows; the tree of "is a Dragon with base power and toughness 4/4 and has flying and "…"".

**Status:** settled (b158). "With" after the new types lists what the object has, as "has" would: the keywords and quoted abilities are granted (layer 6, CR 613.1f) beside the base size (layer 7b, CR 613.4b) by the same static. The renderer says each item after the size with the verb or without it (`syn::gapped`), so "and has flying" and "and flying" read one tree. Only after an `Is` and its `BasePt`: a with-list after the types alone ("is a Vehicle artifact with crew 5") keeps its one item. Corpus at b158: Goddric, Honest Work. Near miss in `round_b158`: "… 1/1 and can't be blocked" is a predicate of the subject, a `Restrict`, not a with-item.
