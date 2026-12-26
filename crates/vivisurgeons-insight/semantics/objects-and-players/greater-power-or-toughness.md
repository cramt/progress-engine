# [greater-power-or-toughness]

**Text:** "if that creature has greater power or toughness than this creature" (Evolving Adaptive), "if it has greater power or toughness than ~" (Hulkling, Burgeoning Bruiser)

**Tree:** `Condition::Or([AmountIs { n: PowerOf(a), op: Gt, value: PowerOf(b) }, AmountIs { n: ToughnessOf(a), op: Gt, value: ToughnessOf(b) }])`, the tree Sharp-Eyed Rookie's spelled-out "if its power is greater than this creature's power or its toughness is greater than this creature's toughness" already reads. Named rewrite `syn::greater_power_or_toughness`: the short form is said through it.

**Status:** settled (b145): CR 702.100a writes evolve as "if that creature's power is greater than this creature's power and/or that creature's toughness is greater than this creature's toughness", so the short form is either comparison holding, never a sum of the two. Evolve's own reminder text stays the keyword. Read only as "<object> has greater power or toughness than <object>". Unread: "has greater power than" alone (Ensign Harry Kim, Operations; Conformer Shuriken, which also needs "equal to the difference"), "if no other creature has greater power" (Getaway Glamer).
